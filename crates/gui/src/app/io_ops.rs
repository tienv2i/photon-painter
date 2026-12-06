use super::*;

impl PainterGuiApp {
    pub(super) fn open_preferences(&mut self, state: &AppState) {
        self.pref_draft = state.preferences.clone();
        self.pref_live_preview = state.preferences.live_preview_default;
        self.pref_dialog_state.request_auto_fit();
        self.pref_open = true;
    }

    pub(super) fn open_new_document(&mut self, state: &AppState) {
        let next_n = state.documents.len() + 1;
        self.new_doc_state
            .open(format!("Untitled-{next_n}"), &self.new_doc_persistence);
        self.new_doc_open = true;
    }

    pub(super) fn open_color_picker(&mut self, target: ColorPickTarget, state: &AppState) {
        let initial = match target {
            ColorPickTarget::Foreground => state.fg_color,
            ColorPickTarget::Background => state.bg_color,
        };
        self.custom_color_target = None;
        self.color_picker_target = target;
        self.color_picker_state
            .open(initial, target == ColorPickTarget::Foreground);
        self.color_picker_open = true;
    }

    pub(super) fn open_size_dialog_color_picker(
        &mut self,
        target: SizeDialogColorTarget,
        initial_rgb: [u8; 3],
    ) {
        self.custom_color_target = Some(target);
        self.color_picker_state.open(initial_rgb, true);
        self.color_picker_open = true;
    }

    pub(super) fn dispatch_new_document_draft(&self, draft: &NewDocumentDraft) {
        self.dispatch(AppCommand::NewDocument {
            title: Some(draft.name.clone()),
            width: Some(draft.width_px),
            height: Some(draft.height_px),
            dpi: Some(draft.ppi),
            unit: Some(map_doc_unit(draft.unit)),
            color_model: Some(map_color_model(draft.color_model)),
            bit_depth: Some(map_bit_depth(draft.bit_depth)),
            color_profile: Some(map_color_profile(draft.color_profile)),
            background_mode: Some(map_bg_mode(draft.bg_mode)),
            background_rgba: Some(draft.bg_preset.rgba()),
            add_empty_layer: Some(draft.add_empty_layer),
        });
    }

    pub(super) fn trigger_open_dialog(&self, ctx: &Context) {
        let filters = vec![
            FileFilterSpec::new(
                "All Supported Images & OpenRaster",
                &[
                    "ora", "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif", "qoi", "tga",
                    "ico", "psd", "jxl", "avif", "heic", "heif", "svg",
                ],
            ),
            FileFilterSpec::new("OpenRaster Project (.ora)", &["ora"]),
            FileFilterSpec::new(
                "Raster Images",
                &[
                    "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif", "qoi",
                ],
            ),
        ];
        self.open_dialog
            .open_files(ctx, "Open Image / OpenRaster", None, filters);
    }

    pub(super) fn trigger_place_image_dialog(&self, ctx: &Context) {
        let filters = vec![FileFilterSpec::new(
            "Images",
            &[
                "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif", "qoi", "tga", "ico",
                "svg", "ora",
            ],
        )];
        self.place_image_dialog
            .open_files(ctx, "Place Image as Layer", None, filters);
    }

    pub(super) fn trigger_import_svg_dialog(&self, ctx: &Context) {
        let filters = vec![FileFilterSpec::new("SVG Vector", &["svg"])];
        self.import_svg_dialog
            .open_files(ctx, "Import SVG as Vector", None, filters);
    }

    pub(super) fn import_svg_as_vector_layer(&mut self, path: &Path, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(err) => {
                self.status_notice = Some(format!("Import SVG failed: {err}"));
                return;
            }
        };
        let mut next_id = self.next_vector_item_id;
        let (_sw, _sh, imported) = match crate::io::import_svg_to_vector_items(&bytes, &mut next_id)
        {
            Ok(res) => res,
            Err(err) => {
                self.status_notice = Some(err);
                return;
            }
        };
        if imported.is_empty() {
            self.status_notice = Some("SVG contains no vector paths".to_owned());
            return;
        }
        self.next_vector_item_id = next_id;
        // Reuse active Vector layer if editable; otherwise create a new Vector layer.
        let target_lid = if let Ok(lid) = self.check_vector_edit_target(doc) {
            lid
        } else {
            let layer_name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("SVG Vector")
                .to_owned();
            self.dispatch(AppCommand::AddLayerOfKind {
                kind: LayerNodeKind::Vector,
                name: Some(layer_name),
                parent_id: None,
            });
            let snap = self.host.core.latest_snapshot();
            let Some(new_doc) = snap.active_document() else {
                return;
            };
            let lid = new_doc.active_layer_id;
            self.layer_pixels.entry(lid).or_insert_with(|| {
                (
                    new_doc.width,
                    new_doc.height,
                    vec![0u8; (new_doc.width as usize) * (new_doc.height as usize) * 4],
                )
            });
            lid
        };
        let snap = self.host.core.latest_snapshot();
        let Some(cur_doc) = snap.active_document() else {
            return;
        };
        let before = self.snapshot_vector_items(target_lid);
        let mut after = before.clone();
        let new_ids: Vec<u64> = imported.iter().map(|it| it.id).collect();
        let count = imported.len();
        after.extend(imported);
        self.vector_layers.insert(target_lid, after.clone());
        self.select_shape_tool.selected_ids = new_ids;
        self.rerender_vector_layer(cur_doc, target_lid, None, None);
        self.push_history(HistoryTransaction {
            doc_id: cur_doc.id,
            label: format!("Import SVG ({count} paths)"),
            deltas: vec![UndoDelta::VectorLayerPatch {
                doc_id: cur_doc.id,
                layer_id: target_lid,
                before,
                after,
            }],
        });
        self.dispatch(AppCommand::MarkDirty { id: cur_doc.id });
        self.status_notice = Some(format!("Imported {count} SVG vector path(s)"));
    }

    pub(super) fn place_image_as_layer(&mut self, path: &Path, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let loaded = match open_document_path(path) {
            Ok(l) => l,
            Err(err) => {
                self.status_notice = Some(format!("Place Image failed: {err}"));
                return;
            }
        };
        let src_w = loaded.width.max(1);
        let src_h = loaded.height.max(1);
        // Flatten loaded image layers into a single RGBA8 buffer
        let src_rgba = if loaded.layers.len() == 1 && !loaded.layers[0].is_vector {
            loaded.layers[0].rgba8.clone()
        } else {
            let mut flat = vec![0u8; (src_w as usize) * (src_h as usize) * 4];
            for l in loaded.layers.iter().rev() {
                if !l.visible || l.rgba8.len() != flat.len() {
                    continue;
                }
                let op = f32::from(l.opacity_pct.min(100)) / 100.0;
                for (dst, src) in flat
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(l.rgba8.as_chunks::<4>().0)
                {
                    let sa = f32::from(src[3]) / 255.0 * op;
                    if sa > 0.0 {
                        *dst = painter_core::engine::composite_stroke_pixel(
                            *dst,
                            [src[0], src[1], src[2]],
                            sa,
                            l.blend_mode,
                            false,
                            false,
                        );
                    }
                }
            }
            flat
        };
        // Fit proportionally if larger than active document; otherwise keep native size
        let (fit_w, fit_h, fit_rgba) = if src_w > doc.width || src_h > doc.height {
            let scale = (doc.width as f32 / src_w as f32).min(doc.height as f32 / src_h as f32);
            let nw = ((src_w as f32 * scale).round() as u32).clamp(1, doc.width);
            let nh = ((src_h as f32 * scale).round() as u32).clamp(1, doc.height);
            let res = painter_core::engine::resample_rgba(
                &src_rgba,
                src_w,
                src_h,
                nw,
                nh,
                ResampleFilter::Bilinear,
            );
            (nw, nh, res)
        } else {
            (src_w, src_h, src_rgba)
        };
        // Center onto document-sized RGBA buffer
        let mut dst = vec![0u8; (doc.width as usize) * (doc.height as usize) * 4];
        let ox = (doc.width.saturating_sub(fit_w)) / 2;
        let oy = (doc.height.saturating_sub(fit_h)) / 2;
        for y in 0..fit_h {
            let src_row = (y as usize) * (fit_w as usize) * 4;
            let dst_row = (((oy + y) as usize) * (doc.width as usize) + (ox as usize)) * 4;
            let row_bytes = (fit_w as usize) * 4;
            dst[dst_row..dst_row + row_bytes]
                .copy_from_slice(&fit_rgba[src_row..src_row + row_bytes]);
        }

        let new_id = doc.layers.iter().map(|l| l.id).max().unwrap_or(0) + 1;
        let layer_name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("Placed Image");
        let insert_idx = doc
            .layers
            .iter()
            .position(|l| l.id == doc.active_layer_id)
            .unwrap_or(0);
        let parent_id = doc.layers.get(insert_idx).and_then(|l| l.parent_id);
        let paint_layer =
            LayerItem::new_of_kind(new_id, LayerNodeKind::Paint, layer_name, parent_id);
        let mut new_layers = doc.layers.clone();
        new_layers.insert(insert_idx, paint_layer.clone());

        let before = self.snapshot_layer_stack(doc);
        let after = LayerStackSnapshot {
            layers: new_layers,
            active_layer_id: new_id,
            content: vec![AddedLayerContent {
                layer: paint_layer,
                pixels: Some((doc.width, doc.height, dst)),
                vector_items: None,
            }],
        };
        if self.restore_layer_stack(doc, &after) {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: format!("Place Image ({layer_name})"),
                deltas: vec![UndoDelta::LayerStack { before, after }],
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
            self.status_notice = Some(format!("Placed \"{layer_name}\" as new layer"));
        }
    }

    pub(super) fn trigger_save_ora_dialog(&self, ctx: &Context, doc: &DocumentTab) {
        let default_name = format!("{}.ora", doc.title);
        let starting_dir = doc
            .file_path
            .as_deref()
            .or(doc.import_path.as_deref())
            .and_then(|p| Path::new(p).parent().map(Path::to_path_buf));
        let filters = vec![FileFilterSpec::new("OpenRaster Project (.ora)", &["ora"])];
        self.save_ora_dialog.save_file(
            ctx,
            "Save As OpenRaster (.ora)",
            starting_dir,
            Some(default_name),
            filters,
        );
    }

    pub(super) fn trigger_export_dialog(&self, ctx: &Context, doc: &DocumentTab) {
        let default_name = format!("{}.png", doc.title);
        let starting_dir = doc
            .import_path
            .as_deref()
            .or(doc.file_path.as_deref())
            .and_then(|p| Path::new(p).parent().map(Path::to_path_buf));
        let filters = vec![
            FileFilterSpec::new("PNG Image (.png)", &["png"]),
            FileFilterSpec::new("JPEG Image (.jpg, .jpeg)", &["jpg", "jpeg"]),
            FileFilterSpec::new("WebP Image (.webp)", &["webp"]),
            FileFilterSpec::new("TIFF Image (.tiff)", &["tiff", "tif"]),
            FileFilterSpec::new("BMP Image (.bmp)", &["bmp"]),
            FileFilterSpec::new("QOI Image (.qoi)", &["qoi"]),
        ];
        self.export_dialog.save_file(
            ctx,
            "Export Image",
            starting_dir,
            Some(default_name),
            filters,
        );
    }

    /// Open any files queued by the OS (startup argv or a forwarded IPC request).
    ///
    /// Runs once per frame and is a no-op when the queue is empty. Opening here rather than in
    /// `PainterGuiApp::new` keeps document decoding inside the GUI frame so failures surface in
    /// the status bar instead of aborting startup.
    pub(super) fn drain_pending_open_paths(&mut self) {
        if self.pending_open_paths.is_empty() {
            return;
        }
        let paths = std::mem::take(&mut self.pending_open_paths);
        for path in paths {
            self.open_path_into_workspace(&path);
        }
    }

    pub(super) fn open_path_into_workspace(&mut self, path: &Path) {
        match open_document_path(path) {
            Ok(loaded) => {
                self.record_recent_file(&loaded.source_path);
                let path_str = loaded.source_path.to_string_lossy().into_owned();
                let (file_path, import_path) = if loaded.is_ora {
                    (Some(path_str.clone()), None)
                } else {
                    (None, Some(path_str.clone()))
                };
                let layer_items: Vec<LayerItem> = loaded
                    .layers
                    .iter()
                    .map(|l| {
                        if let Some(metadata) = &l.metadata {
                            return metadata.clone();
                        }
                        let kind = if l.is_vector {
                            LayerNodeKind::Vector
                        } else {
                            LayerNodeKind::Paint
                        };
                        let mut item = LayerItem::new_of_kind(0, kind, l.name.clone(), None);
                        item.visible = l.visible;
                        item.opacity_pct = l.opacity_pct;
                        item.blend_mode = l.blend_mode;
                        item
                    })
                    .collect();
                self.dispatch(AppCommand::OpenDocument {
                    title: loaded.title.clone(),
                    width: loaded.width,
                    height: loaded.height,
                    dpi: loaded.dpi,
                    file_path,
                    import_path,
                    background_rgba: Some(loaded.background_rgba),
                    layers: layer_items,
                });
                // Associate decoded RGBA8 pixel buffers + Vector/Text objects with newly assigned IDs
                let next_state = self.host.core.latest_snapshot();
                if let Some(doc) = next_state.active_document() {
                    for (item, pix) in doc.layers.iter().zip(loaded.layers) {
                        if pix.is_vector
                            && let Some(vjson) = pix.vector_json.as_deref()
                            && let Ok(mut vec_items) =
                                serde_json::from_str::<Vec<VectorShapeItem>>(vjson)
                        {
                            for vi in &mut vec_items {
                                if vi.id >= self.next_vector_item_id {
                                    self.next_vector_item_id = vi.id.saturating_add(1);
                                }
                                if vi.is_text() {
                                    vi.sync_text_nodes();
                                }
                            }
                            self.restore_vector_layer_snapshot(
                                item.id, pix.width, pix.height, vec_items,
                            );
                            continue;
                        }
                        if let Some((ox, oy, rw, rh, raw)) = pix.surface_pixels {
                            self.layer_surfaces.insert(
                                item.id,
                                painter_core::engine::TiledSurface::from_flat_rgba_at(
                                    ox, oy, rw, rh, &raw,
                                ),
                            );
                        }
                        if !pix.rgba8.is_empty() {
                            self.layer_pixels
                                .insert(item.id, (pix.width, pix.height, pix.rgba8));
                        }
                        self.layer_textures.remove(&item.id);
                    }
                    self.note_doc_pixels_changed(doc.id);
                }
                self.status_notice = Some(format!("Opened {}", loaded.title));
            }
            Err(err) => {
                self.status_notice = Some(format!("Open failed: {err}"));
            }
        }
    }

    pub(super) fn record_recent_file(&mut self, path: &Path) {
        let pb = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.recent_files.retain(|p| p != &pb);
        self.recent_files.insert(0, pb);
        self.recent_files.truncate(10);
        self.persist_recent_files();
    }

    pub(super) fn persist_recent_files(&self) {
        let directory = &self.host.paths.config_dir;
        let path = directory.join("recent_files.json");
        let temporary = directory.join(format!("recent_files.{}.tmp", std::process::id()));
        let result = (|| -> std::io::Result<()> {
            std::fs::create_dir_all(directory)?;
            std::fs::write(&temporary, serde_json::to_vec(&self.recent_files)?)?;
            std::fs::rename(&temporary, path)
        })();
        if let Err(error) = result {
            let _ = std::fs::remove_file(&temporary);
            eprintln!("Could not save recent files: {error}");
        }
    }

    pub(super) fn open_recent_file(&mut self, path: &Path, strings: &Strings) {
        let state = self.host.core.latest_snapshot();
        let already_open = state.documents.iter().rev().find(|doc| {
            doc.file_path
                .as_deref()
                .or(doc.import_path.as_deref())
                .is_some_and(|source| {
                    Path::new(source) == path
                        || std::fs::canonicalize(source).is_ok_and(|source| source == path)
                })
        });
        if let Some(doc) = already_open {
            self.dispatch(AppCommand::SelectDocument { id: Some(doc.id) });
            self.record_recent_file(path);
        } else if matches!(path.try_exists(), Ok(false)) {
            self.recent_files.retain(|entry| entry != path);
            self.persist_recent_files();
            self.status_notice = Some(format!("{}: {}", strings.recent_missing, path.display()));
        } else {
            self.open_path_into_workspace(path);
        }
    }

    pub(super) fn save_document_to_ora(&mut self, doc: &DocumentTab, target: &Path) {
        let mut path = target.to_path_buf();
        if path.extension().is_none() {
            path.set_extension("ora");
        }
        let owned_layers = self.build_doc_layer_buffers(doc);
        let exports: Vec<OraLayerExport<'_>> = owned_layers
            .iter()
            .map(|(name, vis, op, bm, buf, vjson)| OraLayerExport {
                name,
                visible: *vis,
                opacity_pct: *op,
                blend_mode: *bm,
                rgba8: buf,
                vector_json: vjson.as_deref(),
            })
            .collect();
        let tight_surfaces: HashMap<u64, (i32, i32, u32, u32, Vec<u8>)> = doc
            .layers
            .iter()
            .filter(|l| l.kind == LayerNodeKind::Paint)
            .filter_map(|l| {
                self.layer_surfaces
                    .get(&l.id)
                    .and_then(|s| s.to_tight_flat_rgba())
                    .map(|tight| (l.id, tight))
            })
            .collect();
        let native: Vec<_> = doc
            .layers
            .iter()
            .map(|layer| {
                let (pixels, vector_json) = if layer.kind == LayerNodeKind::Vector {
                    (
                        None,
                        serde_json::to_string(&self.snapshot_vector_items(layer.id)).ok(),
                    )
                } else if let Some((ox, oy, rw, rh, rgba)) = tight_surfaces.get(&layer.id) {
                    (Some((rgba.as_slice(), *rw, *rh, *ox, *oy)), None)
                } else {
                    (
                        self.layer_pixels
                            .get(&layer.id)
                            .filter(|(w, h, _)| (*w, *h) == (doc.width, doc.height))
                            .map(|(_, _, pixels)| (pixels.as_slice(), doc.width, doc.height, 0, 0)),
                        None,
                    )
                };
                crate::io::NativeLayerExport {
                    metadata: layer,
                    pixels,
                    vector_json,
                }
            })
            .collect();
        match save_ora_atomic(
            &path,
            doc.width,
            doc.height,
            doc.dpi,
            doc.background_rgba,
            crate::io::OraSaveLayers {
                stack: &exports,
                native: &native,
            },
        ) {
            Ok(()) => {
                self.record_recent_file(&path);
                let title = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned);
                self.dispatch(AppCommand::MarkSaved {
                    id: doc.id,
                    file_path: Some(path.to_string_lossy().into_owned()),
                    title,
                });
                self.status_notice = Some(format!(
                    "Saved {}",
                    path.file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("document.ora")
                ));
            }
            Err(err) => {
                self.status_notice = Some(format!("Save failed: {err}"));
            }
        }
    }

    pub(super) fn export_document_to_raster(
        &mut self,
        doc: &DocumentTab,
        target: &Path,
        mark_saved: bool,
    ) {
        let owned_layers = self.build_doc_layer_buffers(doc);
        let exports: Vec<OraLayerExport<'_>> = owned_layers
            .iter()
            .map(|(name, vis, op, bm, buf, vjson)| OraLayerExport {
                name,
                visible: *vis,
                opacity_pct: *op,
                blend_mode: *bm,
                rgba8: buf,
                vector_json: vjson.as_deref(),
            })
            .collect();
        let flat = composite_flat_rgba8(doc.width, doc.height, doc.background_rgba, &exports);
        match export_raster_atomic(target, doc.width, doc.height, &flat) {
            Ok(()) => {
                if mark_saved {
                    self.dispatch(AppCommand::MarkSaved {
                        id: doc.id,
                        file_path: None,
                        title: None,
                    });
                }
                let action = if mark_saved { "Overwrote" } else { "Exported" };
                self.status_notice = Some(format!(
                    "{action} {}",
                    target
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("image")
                ));
            }
            Err(err) => {
                self.status_notice = Some(format!("Export failed: {err}"));
            }
        }
    }

    pub(super) fn poll_io_dialogs_and_drops(&mut self, ui: &Ui, state: &AppState) {
        let ctx = ui.ctx();
        if let Some(paths) = self.import_brush_tip_dialog.poll()
            && let Some(path) = paths.into_iter().next()
        {
            if let Some(mask) = import_brush_tip_from_file(&path) {
                if let Some(dlg) = self.active_brush_style_dialog.as_mut() {
                    dlg.spec.custom_tip = Some(custom_tip_to_ui(&mask));
                    dlg.dirty = true;
                    dlg.preview_dirty = true;
                } else {
                    self.active_brush_custom_tip = Some(std::sync::Arc::new(mask.clone()));
                }
                self.status_notice = Some(format!(
                    "Imported {}x{} custom brush tip",
                    mask.width, mask.height
                ));
            } else {
                self.status_notice = Some(format!(
                    "Could not import brush tip from {}",
                    path.display()
                ));
            }
        }
        if let Some(paths) = self.import_art_ribbon_dialog.poll()
            && let Some(path) = paths.into_iter().next()
        {
            if let Some(ribbon) = import_art_ribbon_from_file(&path) {
                if let Some(dlg) = self.active_brush_style_dialog.as_mut() {
                    dlg.spec.art_ribbon_image = Some(art_ribbon_to_ui(&ribbon));
                    dlg.spec.art_ribbon_enabled = true;
                    dlg.dirty = true;
                    dlg.preview_dirty = true;
                    dlg.ribbon_tex_dirty = true;
                } else {
                    self.active_art_ribbon = Some(std::sync::Arc::new(ribbon.clone()));
                    self.brush_style.art_ribbon.enabled = true;
                }
                self.status_notice = Some(format!(
                    "Imported {}x{} 3-Slice Art Ribbon artwork",
                    ribbon.width, ribbon.height
                ));
            } else {
                self.status_notice = Some(format!(
                    "Could not import Art Ribbon from {}",
                    path.display()
                ));
            }
        }
        if let Some(paths) = self.open_dialog.poll() {
            for p in paths {
                self.open_path_into_workspace(&p);
            }
        }
        if let Some(paths) = self.place_image_dialog.poll()
            && let Some(path) = paths.into_iter().next()
        {
            self.place_image_as_layer(&path, state);
        }
        if let Some(paths) = self.import_svg_dialog.poll()
            && let Some(path) = paths.into_iter().next()
        {
            self.import_svg_as_vector_layer(&path, state);
        }
        if let Some(path_opt) = self.save_ora_dialog.poll() {
            let pending_close_id = self.pending_save_then_close_doc_id.take();
            if let Some(path) = path_opt {
                let target_doc = pending_close_id
                    .and_then(|id| state.documents.iter().find(|d| d.id == id))
                    .or_else(|| state.active_document());
                if let Some(doc) = target_doc {
                    self.save_document_to_ora(doc, &path);
                }
                if let Some(closed_id) = pending_close_id {
                    self.pending_close_queue.retain(|&id| id != closed_id);
                    self.release_document_resources(closed_id);
                    self.dispatch(AppCommand::CloseDocument { id: closed_id });
                    self.advance_pending_close_queue(ctx, state);
                }
            } else if pending_close_id.is_some() {
                // User cancelled the Save dialog — abort closing the remaining queue.
                self.pending_close_queue.clear();
                self.pending_close_quit = false;
            }
        }
        if let Some(path) = self.vector_export_dialog.poll() {
            let target = self.vector_export_target.take();
            if let (Some(path), Some((doc_id, layer_id))) = (path, target)
                && let Some(doc) = state.documents.iter().find(|doc| doc.id == doc_id)
                && let Some(layer) = doc.layers.iter().find(|layer| layer.id == layer_id)
            {
                let path = path.with_extension("svg");
                let items = self.snapshot_vector_items(layer_id);
                self.status_notice = Some(
                    match crate::io::export_vector_svg_atomic(
                        &path,
                        doc.width,
                        doc.height,
                        layer.opacity_pct,
                        &items,
                    ) {
                        Ok(()) => format!("Exported {}", path.display()),
                        Err(err) => format!("Export failed: {err}"),
                    },
                );
            }
        }
        if let Some(Some(path)) = self.export_dialog.poll()
            && let Some(doc) = state.active_document()
        {
            self.export_document_to_raster(doc, &path, false);
        }
        let drop = poll_file_drop(ctx);
        if drop.hovering_count > 0 {
            paint_drop_overlay(
                ui,
                ctx.content_rect(),
                &format!(
                    "Drop {} file(s) to open in Photon Painter",
                    drop.hovering_count
                ),
            );
        }
        for p in drop.dropped_paths {
            self.open_path_into_workspace(&p);
        }
    }
}
