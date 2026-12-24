use super::*;

impl Engine {
    // ----- images -----------------------------------------------------------

    /// Removes an image with its placements. Placements in the terminal go
    /// by command when the image's screen is active, otherwise at the next
    /// `sync` on that screen.
    pub(super) fn remove_image(&mut self, alt: bool, id: u32, out: &mut Vec<GraphicsCommand>) {
        let store = &mut self.stores[alt as usize];
        if let Some(image) = store.images.remove(&id) {
            self.used -= image.bytes;
            self.removed += 1;
            let before = store.metas.len();
            store.metas.retain(|_, p| p.image != id);
            store.virtuals.retain(|v| v.image != id);
            if store.metas.len() != before {
                if alt == self.alt {
                    out.push(GraphicsCommand::Delete(DeleteTarget::Image(id)));
                } else {
                    self.stale = true;
                }
            }
            self.cancel_decode(&image);
        }
    }

    /// Frees images without a client id that have no placements left.
    pub(super) fn free_orphans(&mut self, out: &mut Vec<GraphicsCommand>) {
        let store = self.store();
        let orphans: Vec<u32> = store
            .images
            .values()
            .filter(|i| !i.client && !store.is_placed(i.id))
            .map(|i| i.id)
            .collect();
        for id in orphans {
            self.remove_image(self.alt, id, out);
        }
    }

    /// Makes room for `need` more bytes. Returns false if the budget is too
    /// small.
    pub(super) fn evict(&mut self, need: usize, out: &mut Vec<GraphicsCommand>) -> bool {
        if need > self.budget {
            return false;
        }
        while self.used + need > self.budget {
            let mut best: Option<((bool, u64), bool, u32)> = None;
            for (si, store) in self.stores.iter().enumerate() {
                let active = si == self.alt as usize;
                // Images on screen go last. Images of virtual placements count
                // as visible: whether placeholder cells show them is not known
                // here.
                let visible: HashSet<u32> = if active {
                    store
                        .metas
                        .values()
                        .filter(|p| p.on_screen)
                        .map(|p| p.image)
                        .chain(store.virtuals.iter().map(|v| v.image))
                        .collect()
                } else {
                    HashSet::new()
                };
                for image in store.images.values() {
                    let key = (visible.contains(&image.id), image.used);
                    if best.as_ref().is_none_or(|b| key < b.0) {
                        best = Some((key, si == 1, image.id));
                    }
                }
            }
            match best {
                Some((_, alt, id)) => self.remove_image(alt, id, out),
                None => return false,
            }
        }
        true
    }

    pub(super) fn insert_image(&mut self, image: Image, out: &mut Vec<GraphicsCommand>) {
        if self.store().images.len() >= MAX_IMAGES {
            let oldest = self
                .store()
                .images
                .values()
                .min_by_key(|i| i.used)
                .map(|i| i.id);
            if let Some(oldest) = oldest {
                self.remove_image(self.alt, oldest, out);
            }
        }
        self.used += image.bytes;
        self.store_mut().images.insert(image.id, image);
    }

    // ----- replies ----------------------------------------------------------

    pub(super) fn reply(
        &mut self,
        keys: &str,
        quiet: u32,
        result: Result<(), String>,
        out: &mut Vec<GraphicsCommand>,
    ) {
        if let Some(text) = reply_text(keys, quiet, &result) {
            out.push(GraphicsCommand::Reply(text.into_bytes()));
        }
    }

    /// True while replies have to wait for a decode.
    pub(crate) fn replies_waiting(&self) -> bool {
        !self.queue.is_empty() || !self.fresh.is_empty()
    }

    /// Moves the terminal's replies (all produced before the command that
    /// just ended) into the queue, then that command's pending replies.
    pub(super) fn collect_replies(&mut self, term: &mut Terminal) {
        if !self.replies_waiting() {
            return;
        }
        let r = term.take_replies();
        if !r.is_empty() {
            self.queue.push_back(Slot::Ready(r));
        }
        self.queue.extend(self.fresh.drain(..));
    }

    /// Replies that may be sent now, in order.
    pub(crate) fn take_replies(&mut self, term: &mut Terminal) -> Vec<u8> {
        if !self.replies_waiting() {
            return term.take_replies();
        }
        self.collect_replies(term);
        let mut out = Vec::new();
        while let Some(Slot::Ready(_)) = self.queue.front() {
            if let Some(Slot::Ready(bytes)) = self.queue.pop_front() {
                out.extend_from_slice(&bytes);
            }
        }
        out
    }

    /// Takes finished decodes. Returns true if anything changed.
    pub(crate) fn poll_into(&mut self, out: &mut Vec<GraphicsCommand>) -> bool {
        let Some(worker) = &self.worker else {
            return false;
        };
        let mut done = Vec::new();
        while let Ok(result) = worker.done.try_recv() {
            done.push(result);
        }
        let changed = !done.is_empty();
        for (job, result) in done {
            let found = (0..2).find_map(|s| {
                self.stores[s]
                    .images
                    .values()
                    .find(|i| i.job == job)
                    .map(|i| (s == 1, i.id))
            });
            let result = match (found, result) {
                (Some((alt, id)), Ok(pixels)) => {
                    let image = self.stores[alt as usize]
                        .images
                        .get_mut(&id)
                        .expect("found above");
                    // Done: removing the image below no longer cancels.
                    image.job = 0;
                    image.cancel = None;
                    if pixels.width == image.width && pixels.height == image.height {
                        image.pixels = Some(Arc::new(pixels));
                        Ok(())
                    } else {
                        self.remove_image(alt, id, out);
                        Err("EBADF:size changed while decoding".to_string())
                    }
                }
                (Some((alt, id)), Err(e)) => {
                    if let Some(image) = self.stores[alt as usize].images.get_mut(&id) {
                        image.job = 0;
                        image.cancel = None;
                    }
                    self.remove_image(alt, id, out);
                    Err(e)
                }
                // Removed while decoding: its reply went out then.
                (None, _) => continue,
            };
            self.resolve(job, &result);
        }
        changed
    }
}

pub(super) fn reply_text(keys: &str, quiet: u32, result: &Result<(), String>) -> Option<String> {
    if keys.is_empty() {
        return None;
    }
    let msg = match result {
        Ok(()) if quiet == 0 => "OK",
        Err(e) if quiet < 2 => e.as_str(),
        _ => return None,
    };
    Some(format!("\x1b_G{keys};{msg}\x1b\\"))
}
