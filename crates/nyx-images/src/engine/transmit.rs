use super::*;

impl Engine {
    // ----- kitty ------------------------------------------------------------

    pub(super) fn apc_put(&mut self, mut data: &[u8]) {
        if self.apc.mode == ApcMode::Control {
            match data.iter().position(|&b| b == b';') {
                Some(semi) => {
                    self.push_control(&data[..semi]);
                    self.begin_payload();
                    data = &data[semi + 1..];
                }
                None => {
                    self.push_control(data);
                    return;
                }
            }
        }
        if self.apc.mode == ApcMode::Payload && !data.is_empty() {
            if self.apc.to_loading {
                if let Some(loading) = &mut self.loading
                    && loading.error.is_none()
                {
                    let limit = self.budget;
                    if loading.b64.feed(data, &mut loading.data, limit).is_err() {
                        loading.error = Some("EFBIG:transmission too large".into());
                        loading.data = Vec::new();
                    }
                }
            } else if self
                .apc
                .b64
                .feed(data, &mut self.apc.payload, MAX_CONTROL)
                .is_err()
            {
                self.apc.overflow = true;
            }
        }
    }

    fn push_control(&mut self, data: &[u8]) {
        if self.apc.control.len() + data.len() > MAX_CONTROL {
            self.apc.overflow = true;
        } else {
            self.apc.control.extend_from_slice(data);
        }
    }

    fn begin_payload(&mut self) {
        self.apc.mode = ApcMode::Payload;
        let cmd = if self.apc.overflow {
            Err("EINVAL:control data too long".to_string())
        } else {
            Command::parse(&self.apc.control)
        };
        if let Ok(cmd) = &cmd {
            let continuation = self
                .loading
                .as_ref()
                .is_some_and(|l| is_continuation(cmd, &l.cmd));
            let direct = cmd.medium == b'd' && matches!(cmd.action, b't' | b'T' | b'q');
            self.apc.continuation = continuation;
            if continuation {
                self.apc.to_loading = true;
            } else if direct {
                // A query between the chunks of a transmission is answered on
                // its own and does not cancel the transmission.
                if cmd.action == b'q'
                    && self.held.is_none()
                    && self.loading.as_ref().is_some_and(|l| l.cmd.action != b'q')
                {
                    self.held = self.loading.take();
                }
                self.loading = Some(Loading {
                    cmd: cmd.clone(),
                    data: Vec::new(),
                    b64: base64::Decoder::default(),
                    error: None,
                });
                self.apc.to_loading = true;
            }
        }
        self.apc.cmd = Some(cmd);
    }

    pub(super) fn apc_end(&mut self, terminated: bool, out: &mut Vec<GraphicsCommand>) {
        let mode = std::mem::take(&mut self.apc.mode);
        if mode == ApcMode::Ignore {
            return;
        }
        if mode == ApcMode::Control {
            self.begin_payload();
        }
        let Some(cmd) = self.apc.cmd.take() else {
            return;
        };
        if !terminated {
            if self.apc.to_loading {
                self.loading = self.held.take();
            }
            return;
        }
        self.poll_into(out);
        // Without readable keys there is no id to reply to.
        if let Ok(cmd) = cmd {
            self.execute(cmd, out);
        }
    }

    fn execute(&mut self, cmd: Command, out: &mut Vec<GraphicsCommand>) {
        match cmd.action {
            b't' | b'T' | b'q' => {
                if self.apc.to_loading {
                    let Some(loading) = self.loading.as_mut() else {
                        return;
                    };
                    loading.cmd.more = cmd.more;
                    if self.apc.continuation && cmd.has(b'q') {
                        loading.cmd.quiet = cmd.quiet;
                    }
                    if loading.cmd.more {
                        return;
                    }
                    let Some(loading) = self.loading.take() else {
                        return;
                    };
                    self.loading = self.held.take();
                    let data = match loading.error {
                        Some(e) => Err(e),
                        None => Ok(loading.data),
                    };
                    self.transmit(loading.cmd, data, out);
                } else {
                    let data = if self.apc.overflow {
                        Err("EINVAL:file name too long".to_string())
                    } else {
                        medium::read(&cmd, &self.apc.payload, self.budget)
                    };
                    self.transmit(cmd, data, out);
                }
            }
            b'p' => {
                let found = if cmd.id != 0 {
                    Some(cmd.id).filter(|id| self.store().images.contains_key(id))
                } else if cmd.number != 0 {
                    self.store().by_number(cmd.number)
                } else {
                    None
                };
                let keys = cmd.reply_keys(found.unwrap_or(cmd.id));
                match found {
                    Some(id) => {
                        let result = self.place(id, &cmd, out);
                        self.reply(&keys, cmd.quiet, result, out);
                    }
                    None => self.reply(&keys, cmd.quiet, Err("ENOENT:no such image".into()), out),
                }
            }
            b'd' => self.delete(&cmd, out),
            _ => {
                // Animation (a=f, a=a, a=c) and anything else.
                let keys = cmd.reply_keys(cmd.id);
                self.reply(
                    &keys,
                    cmd.quiet,
                    Err("EINVAL:unsupported action".into()),
                    out,
                );
            }
        }
    }

    fn transmit(
        &mut self,
        cmd: Command,
        data: Result<Vec<u8>, String>,
        out: &mut Vec<GraphicsCommand>,
    ) {
        let query = cmd.action == b'q';
        let id = if cmd.id != 0 || query || cmd.number == 0 {
            cmd.id
        } else {
            self.store_mut().internal_id()
        };
        let keys = cmd.reply_keys(id);
        let prepared = data.and_then(|data| self.prepare(&cmd, data, query));
        let (width, height, ready) = match prepared {
            Ok(p) => p,
            Err(e) => {
                self.reply(&keys, cmd.quiet, Err(e), out);
                return;
            }
        };
        if query {
            self.reply(&keys, cmd.quiet, Ok(()), out);
            return;
        }
        let bytes = width as usize * height as usize * 4;
        let (client, id) = if id == 0 {
            (false, self.store_mut().internal_id())
        } else {
            (true, id)
        };
        // A new transmission under the same id replaces the image and its
        // placements.
        self.remove_image(self.alt, id, out);
        if !self.evict(bytes, out) {
            self.reply(
                &keys,
                cmd.quiet,
                Err("ENOSPC:image larger than the memory budget".into()),
                out,
            );
            return;
        }
        self.tick += 1;
        let (pixels, job, cancel) = match ready {
            Ready::Now(pixels) => (Some(Arc::new(pixels)), 0, None),
            Ready::Later(format, data) => match self.submit(format, data) {
                Ok((job, cancel)) => (None, job, Some(cancel)),
                Err(e) => {
                    self.reply(&keys, cmd.quiet, Err(e), out);
                    return;
                }
            },
        };
        let image = Image {
            id,
            client,
            number: cmd.number,
            uid: NEXT_UID.fetch_add(1, Ordering::Relaxed),
            width,
            height,
            pixels,
            job,
            cancel,
            bytes,
            used: self.tick,
            word: Arc::default(),
        };
        self.insert_image(image, out);

        let mut result = Ok(());
        if cmd.action == b'T' {
            result = self.place(id, &cmd, out);
        }
        if job != 0 && result.is_ok() && client {
            // A reply that may still turn into an error waits in line; one
            // that can never be sent does not hold anything up.
            if cmd.quiet < 2 {
                self.fresh.push(Slot::Pending {
                    job,
                    keys,
                    quiet: cmd.quiet,
                });
            }
        } else if client {
            self.reply(&keys, cmd.quiet, result, out);
        }
        if !client && cmd.action != b'T' {
            self.free_orphans(out);
        }
    }

    /// Validates and decodes (or schedules decoding of) transmitted data.
    fn prepare(
        &mut self,
        cmd: &Command,
        data: Vec<u8>,
        query: bool,
    ) -> Result<(u32, u32, Ready), String> {
        let raw_bpp = match cmd.format {
            24 => Some(3),
            32 => Some(4),
            100 => None,
            f => return Err(format!("EINVAL:unknown format {f}")),
        };
        // Raw pixels are refused by their declared size before anything is
        // inflated or copied, as PNGs are by their header.
        if raw_bpp.is_some() && decode::checked_size(cmd.width, cmd.height)? > self.budget {
            return Err("ENOSPC:image larger than the memory budget".into());
        }
        let data = match cmd.compression {
            0 => data,
            b'z' => {
                let limit = match raw_bpp {
                    Some(bpp) => decode::checked_size(cmd.width, cmd.height)? / 4 * bpp,
                    None => self.budget,
                };
                decode::inflate(&data, limit.min(self.budget))?
            }
            c => return Err(format!("EINVAL:unknown compression {}", c as char)),
        };
        if data.is_empty() {
            return Err("ENODATA:no image data".into());
        }
        match raw_bpp {
            Some(bpp) => {
                let pixels = decode::raw(&data, cmd.width, cmd.height, bpp)?;
                Ok((pixels.width, pixels.height, Ready::Now(pixels)))
            }
            None => {
                if decode::sniff(&data) != Some(Format::Png) {
                    return Err("EBADF:not a PNG".into());
                }
                self.prepare_encoded(Format::Png, data, query)
            }
        }
    }

    pub(super) fn prepare_encoded(
        &mut self,
        format: Format,
        data: Vec<u8>,
        sync: bool,
    ) -> Result<(u32, u32, Ready), String> {
        let (w, h) = decode::dimensions(format, &data)?;
        // Refused before decoding, so that a small file declaring a huge
        // image never allocates its pixels.
        if w as usize * h as usize * 4 > self.budget {
            return Err("ENOSPC:image larger than the memory budget".into());
        }
        if !sync && self.waker.is_some() && w as u64 * h as u64 > ASYNC_PIXELS {
            return Ok((w, h, Ready::Later(format, data)));
        }
        let pixels = decode::decode(format, &data)?;
        Ok((pixels.width, pixels.height, Ready::Now(pixels)))
    }

    pub(super) fn submit(&mut self, format: Format, data: Vec<u8>) -> Result<(u64, Arc<AtomicBool>), String> {
        if self.worker.is_none() {
            let waker = self.waker.clone().ok_or("EINVAL:no decoder")?;
            self.worker = Some(Worker::spawn(waker).ok_or("EINVAL:cannot start decoder")?);
        }
        self.next_job += 1;
        let id = self.next_job;
        let worker = self.worker.as_ref().ok_or("EINVAL:no decoder")?;
        let cancel = Arc::new(AtomicBool::new(false));
        worker
            .jobs
            .send(Job {
                id,
                format,
                data,
                cancel: cancel.clone(),
            })
            .map_err(|_| "EINVAL:decoder stopped")?;
        Ok((id, cancel))
    }
}

pub(super) enum Ready {
    Now(Pixels),
    Later(Format, Vec<u8>),
}

/// Whether `cmd` continues the chunked transmission started by `first`.
/// After the first chunk only `m` and `q` count, as in kitty: any other keys
/// a direct transmission repeats (or changes) are ignored. A query between
/// the chunks of a transmission is a command of its own.
fn is_continuation(cmd: &Command, first: &Command) -> bool {
    cmd.medium == b'd'
        && match cmd.action {
            b't' | b'T' => true,
            b'q' => first.action == b'q',
            _ => false,
        }
}
