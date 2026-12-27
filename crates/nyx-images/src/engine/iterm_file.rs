use super::*;

impl Engine {
    // ----- iTerm2 -----------------------------------------------------------

    pub(super) fn iterm_put(&mut self, chunk: &[u8]) {
        match &mut self.iterm {
            Iterm::Ignore => {}
            Iterm::Args(buf) => {
                let colon = chunk.iter().position(|&b| b == b':');
                let head = &chunk[..colon.unwrap_or(chunk.len())];
                if buf.len() + head.len() > MAX_CONTROL {
                    self.iterm = Iterm::Ignore;
                    return;
                }
                buf.extend_from_slice(head);
                let Some(colon) = colon else {
                    return;
                };
                // Only `File=` carries a whole image; multipart transfers
                // are not supported.
                let Some(args) = buf.strip_prefix(b"File=") else {
                    self.iterm = Iterm::Ignore;
                    return;
                };
                let args = iterm::Args::parse(args);
                if !args.inline {
                    // A download: dropped without decoding or storing it.
                    self.iterm = Iterm::Ignore;
                    return;
                }
                let limit = self.budget.min(MAX_ITERM_FILE);
                self.iterm = Iterm::Data {
                    args,
                    data: Vec::new(),
                    b64: base64::Decoder::default(),
                    limit,
                };
                self.iterm_put(&chunk[colon + 1..]);
            }
            Iterm::Data {
                data, b64, limit, ..
            } => {
                if b64.feed(chunk, data, *limit).is_err() {
                    self.iterm = Iterm::Ignore;
                }
            }
        }
    }

    pub(super) fn iterm_end(&mut self, state: Iterm, out: &mut Vec<GraphicsCommand>) {
        let Iterm::Data { args, data, .. } = state else {
            return;
        };
        if args.size.is_some_and(|s| s != data.len()) && args.size != Some(0) {
            // A size mismatch means the transfer was damaged.
            return;
        }
        let Some(format) = decode::sniff(&data) else {
            return;
        };
        let Ok((iw, ih, ready)) = self.prepare_encoded(format, data, false) else {
            return;
        };
        let bytes = iw as usize * ih as usize * 4;
        if !self.evict(bytes, out) {
            return;
        }
        let (pixels, job, cancel) = match ready {
            Ready::Now(pixels) => (Some(Arc::new(pixels)), 0, None),
            Ready::Later(format, data) => match self.submit(format, data) {
                Ok((job, cancel)) => (None, job, Some(cancel)),
                Err(_) => return,
            },
        };
        self.tick += 1;
        let id = self.store_mut().internal_id();
        let image = Image {
            id,
            client: false,
            number: 0,
            uid: NEXT_UID.fetch_add(1, Ordering::Relaxed),
            width: iw,
            height: ih,
            pixels,
            job,
            cancel,
            bytes,
            used: self.tick,
            word: Arc::default(),
        };
        self.insert_image(image, out);

        let (cw, ch) = (self.cell.0 as f32, self.cell.1 as f32);
        let (screen_w, screen_h) = (self.ctx.cols as f32 * cw, self.ctx.lines as f32 * ch);
        let (iwf, ihf) = (iw as f32, ih as f32);
        let w = args.width.px(cw, screen_w);
        let h = args.height.px(ch, screen_h);
        let (dw, dh) = match (w, h) {
            (None, None) => {
                let scale = (screen_w / iwf).min(1.0);
                (iwf * scale, ihf * scale)
            }
            (Some(w), None) => (w, w * ihf / iwf),
            (None, Some(h)) => (h * iwf / ihf, h),
            (Some(w), Some(h)) if args.preserve_aspect => {
                let scale = (w / iwf).min(h / ihf);
                (iwf * scale, ihf * scale)
            }
            (Some(w), Some(h)) => (w, h),
        };
        // Width is limited to the screen above; a height left to the image
        // is limited to iTerm2's 255 rows, the width shrinking with it.
        let max_h = ITERM_MAX_ROWS as f32 * ch;
        let (dw, dh) = if h.is_none() && dh > max_h {
            (dw * max_h / dh, max_h)
        } else {
            (dw, dh)
        };
        let (dw, dh) = (
            dw.clamp(1.0, MAX_CELLS as f32 * cw),
            dh.clamp(1.0, MAX_CELLS as f32 * ch),
        );
        let src = [0.0, 0.0, iwf, ihf];
        self.add_placement(id, 0, src, (dw, dh), (0.0, 0.0), (0, 0), 0, true, out);
    }
}
