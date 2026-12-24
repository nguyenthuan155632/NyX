use super::*;

impl Engine {
    /// Puts image `id` at the cursor (or makes a virtual placement).
    pub(super) fn place(
        &mut self,
        id: u32,
        cmd: &Command,
        out: &mut Vec<GraphicsCommand>,
    ) -> Result<(), String> {
        if cmd.has(b'P') || cmd.has(b'Q') {
            return Err("EINVAL:relative placements are not supported".into());
        }
        let (cw, ch) = (self.cell.0 as f32, self.cell.1 as f32);
        let image = self.store().images.get(&id).ok_or("ENOENT:no such image")?;
        let (iw, ih) = (image.width, image.height);
        let x = cmd.src_x.min(iw);
        let y = cmd.src_y.min(ih);
        let sw = if cmd.src_w == 0 {
            iw - x
        } else {
            cmd.src_w.min(iw - x)
        };
        let sh = if cmd.src_h == 0 {
            ih - y
        } else {
            cmd.src_h.min(ih - y)
        };
        if sw == 0 || sh == 0 {
            return Err("EINVAL:empty source rectangle".into());
        }
        let (cols, rows) = (cmd.cols.min(MAX_CELLS), cmd.rows.min(MAX_CELLS));
        let src = [x as f32, y as f32, sw as f32, sh as f32];
        if cmd.unicode != 0 {
            // Shown only through placeholder cells: not at the cursor, and
            // the cursor stays where it is.
            self.add_virtual(Virtual {
                image: id,
                id: cmd.placement,
                cols,
                rows,
                src,
                z: cmd.z,
            });
            return Ok(());
        }
        let x_off = (cmd.x_off as f32).min(cw - 1.0);
        let y_off = (cmd.y_off as f32).min(ch - 1.0);
        // As in kitty, an image given `c` or `r` ends at the edge of those
        // cells: the offset into the first cell comes out of its size. With
        // neither it keeps its own size and the offset adds to the cells.
        let (dw, dh) = match (cols, rows) {
            (0, 0) => (sw as f32, sh as f32),
            (c, 0) => {
                let w = c as f32 * cw - x_off;
                (w, w * sh as f32 / sw as f32)
            }
            (0, r) => {
                let h = r as f32 * ch - y_off;
                (h * sw as f32 / sh as f32, h)
            }
            (c, r) => (c as f32 * cw - x_off, r as f32 * ch - y_off),
        };
        self.add_placement(
            id,
            cmd.placement,
            src,
            (dw, dh),
            (x_off, y_off),
            (cols, rows),
            cmd.z,
            cmd.cursor_movement != 1,
            out,
        );
        Ok(())
    }

    fn add_virtual(&mut self, v: Virtual) {
        self.tick += 1;
        let tick = self.tick;
        let store = self.store_mut();
        // A new placement with the same id replaces the old one, as for
        // ordinary placements; id 0 too, so that repeating the command does
        // not pile up placements.
        store
            .virtuals
            .retain(|old| !(old.image == v.image && old.id == v.id));
        if store.virtuals.len() >= MAX_PLACEMENTS {
            store.virtuals.remove(0);
        }
        if let Some(image) = store.images.get_mut(&v.image) {
            image.used = tick;
        }
        store.virtuals.push(v);
    }

    fn next_pid(&mut self) -> u32 {
        loop {
            self.next_pid = self.next_pid.wrapping_add(1).max(1);
            let pid = self.next_pid;
            if !self.stores.iter().any(|s| s.metas.contains_key(&pid)) {
                return pid;
            }
        }
    }

    /// Adds a placement of `dw` x `dh` pixels at the cursor.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn add_placement(
        &mut self,
        image: u32,
        client_pid: u32,
        src: [f32; 4],
        (dw, dh): (f32, f32),
        (x_off, y_off): (f32, f32),
        (cols, rows): (u32, u32),
        z: i32,
        move_cursor: bool,
        out: &mut Vec<GraphicsCommand>,
    ) {
        let (cw, ch) = (self.cell.0 as f32, self.cell.1 as f32);
        let cells = |n: u32, len: f32, cell: f32| {
            if n != 0 {
                n
            } else {
                ((len / cell).ceil() as u32).clamp(1, MAX_CELLS)
            }
        };
        let cols = cells(cols, x_off + dw, cw);
        let rows = cells(rows, y_off + dh, ch);
        self.tick += 1;
        let tick = self.tick;
        let pid = self.next_pid();
        let alt = self.alt;
        let store = &mut self.stores[alt as usize];
        // The same client placement id replaces the earlier placement.
        if client_pid != 0 {
            let old: Vec<u32> = store
                .metas
                .iter()
                .filter(|(_, m)| m.image == image && m.client_pid == client_pid)
                .map(|(pid, _)| *pid)
                .collect();
            for old in old {
                store.metas.remove(&old);
                out.push(GraphicsCommand::Delete(DeleteTarget::Placement {
                    image_id: image,
                    placement_id: old,
                }));
            }
        }
        if store.metas.len() >= MAX_PLACEMENTS {
            let oldest = store
                .metas
                .iter()
                .min_by_key(|(_, m)| m.tick)
                .map(|(pid, m)| (*pid, m.image));
            if let Some((old, old_image)) = oldest {
                store.metas.remove(&old);
                out.push(GraphicsCommand::Delete(DeleteTarget::Placement {
                    image_id: old_image,
                    placement_id: old,
                }));
            }
        }
        let uid = store.images.get(&image).map_or(0, |i| i.uid);
        store.metas.insert(
            pid,
            Meta {
                image,
                uid,
                client_pid,
                src,
                x_off: x_off / cw,
                y_off: y_off / ch,
                w: (dw / cw).min(MAX_CELLS as f32),
                h: (dh / ch).min(MAX_CELLS as f32),
                z,
                tick,
                on_screen: true,
            },
        );
        if let Some(image) = store.images.get_mut(&image) {
            image.used = tick;
        }
        out.push(GraphicsCommand::Place {
            image_id: image,
            placement_id: pid,
            cols: cols as u16,
            rows: rows as u16,
            offset_px: (x_off as u16, y_off as u16),
            z,
            move_cursor,
        });
        if move_cursor && self.ctx.col + cols as usize >= self.ctx.cols {
            self.deferred.push(Deferred::WrapCursor {
                start: self.ctx.line,
                rows: rows.max(1) as usize,
            });
        }
    }

    pub(super) fn delete(&mut self, cmd: &Command, out: &mut Vec<GraphicsCommand>) {
        let what = cmd.delete;
        let free = what.is_ascii_uppercase();
        let alt = self.alt;
        let lines = self.ctx.lines;
        let (cx, cy) = (cmd.src_x as i64 - 1, cmd.src_y as i64 - 1);
        let cell = |v: i64| u16::try_from(v).ok();
        // Images whose placements were all selected; `None` when the
        // selection is by position and only the terminal knows.
        let mut targets: Option<Vec<u32>> = None;
        let mut by_position = Vec::new();
        match what.to_ascii_lowercase() {
            // Only deletes by image id, number or id range reach virtual
            // placements: the others select by screen position, which
            // virtual placements do not have.
            b'a' => {
                // Placements visible on screen: every placement crossing a
                // screen line.
                for l in 0..lines.min(u16::MAX as usize) {
                    by_position.push(DeleteTarget::Row(l as u16));
                }
            }
            b'c' => {
                if let (Some(c), Some(l)) = (cell(self.ctx.col as i64), cell(self.ctx.line as i64))
                {
                    by_position.push(DeleteTarget::AtCell(c, l));
                }
            }
            b'p' => {
                if let (Some(c), Some(l)) = (cell(cx), cell(cy)) {
                    by_position.push(DeleteTarget::AtCell(c, l));
                }
            }
            b'q' => self.deferred.push(Deferred::AtCellZ {
                col: cx,
                line: cy,
                z: cmd.z,
            }),
            b'x' => {
                if let Some(c) = cell(cx) {
                    by_position.push(DeleteTarget::Column(c));
                }
            }
            b'y' => {
                if let Some(l) = cell(cy) {
                    by_position.push(DeleteTarget::Row(l));
                }
            }
            b'z' => by_position.push(DeleteTarget::ZIndex(cmd.z)),
            b'i' => {
                self.delete_image_placements(cmd.id, cmd.placement, out);
                targets = Some(vec![cmd.id]);
            }
            b'n' => {
                let found = self.store().by_number(cmd.number);
                if let Some(image) = found {
                    self.delete_image_placements(image, cmd.placement, out);
                }
                targets = Some(found.into_iter().collect());
            }
            b'r' => {
                let range = cmd.src_x..=cmd.src_y;
                let ids: Vec<u32> = self
                    .store()
                    .images
                    .keys()
                    .copied()
                    .filter(|id| range.contains(id))
                    .collect();
                for &id in &ids {
                    self.delete_image_placements(id, 0, out);
                }
                targets = Some(ids);
            }
            _ => return,
        }
        out.extend(by_position.into_iter().map(GraphicsCommand::Delete));
        let positional = targets.is_none();
        if positional {
            // The terminal knows which placements went; the store learns it
            // at the next sync.
            self.stale = true;
        }
        if free {
            match targets {
                Some(ids) => {
                    let store = &self.stores[alt as usize];
                    let unplaced: Vec<u32> = ids
                        .into_iter()
                        .filter(|id| store.images.contains_key(id) && !store.is_placed(*id))
                        .collect();
                    for id in unplaced {
                        self.remove_image(alt, id, out);
                    }
                }
                None => self.deferred.push(Deferred::FreeUnplaced),
            }
        }
        if !positional {
            self.free_orphans(out);
        }
    }

    /// Deletes the placements (ordinary and virtual) of image `id`, or only
    /// those with client placement id `pid` when it is not 0.
    fn delete_image_placements(&mut self, id: u32, pid: u32, out: &mut Vec<GraphicsCommand>) {
        let store = self.store_mut();
        store
            .virtuals
            .retain(|v| !(v.image == id && (pid == 0 || v.id == pid)));
        if pid == 0 {
            let before = store.metas.len();
            store.metas.retain(|_, m| m.image != id);
            if store.metas.len() != before {
                out.push(GraphicsCommand::Delete(DeleteTarget::Image(id)));
            }
        } else {
            let gone: Vec<u32> = store
                .metas
                .iter()
                .filter(|(_, m)| m.image == id && m.client_pid == pid)
                .map(|(p, _)| *p)
                .collect();
            for p in gone {
                store.metas.remove(&p);
                out.push(GraphicsCommand::Delete(DeleteTarget::Placement {
                    image_id: id,
                    placement_id: p,
                }));
            }
        }
    }
}
