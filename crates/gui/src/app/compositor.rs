use super::*;

impl PainterGuiApp {
    /// Flattened document texture for the idle/GPU-unsafe display path, cached by pixel revision.
    ///
    /// This is what makes non-Normal blend modes, fills, groups and masks visible at all: the
    /// per-layer GPU mesh path only tints alpha.
    pub(super) fn doc_display_composite_texture(
        &mut self,
        ctx: &Context,
        doc: &DocumentTab,
    ) -> TextureHandle {
        let key: DisplayKey = (
            doc.id,
            self.doc_pixel_revision(doc.id),
            Self::doc_style_key(doc),
            self.canvas_tex_filter,
        );
        if let Some((cached, texture)) = &self.doc_display_composite
            && *cached == key
        {
            return texture.clone();
        }
        let options = Self::canvas_texture_options(self.canvas_tex_filter);
        // Fast path: dirty-rect incremental compositing + GPU `set_partial` upload when only a
        // sub-rect changed (e.g. brush stroke or vector live edit) and document style/size/filter
        // are unchanged.
        let pending_dirty = self.doc_dirty_rects.remove(&doc.id).flatten();
        if let Some(dirty) = pending_dirty
            && let Some((cached, existing)) = self.doc_display_composite.as_mut()
            && cached.0 == doc.id
            && cached.2 == key.2
            && cached.3 == key.3
            && let Some((buf_doc, bw, bh, ref mut buf)) = self.doc_display_composite_rgba
            && buf_doc == doc.id
            && bw == doc.width
            && bh == doc.height
            && let Some(applied) =
                painter_core::engine::layer_effects::composite_with_layer_effects_in_rect(
                    doc.width,
                    doc.height,
                    &doc.layers,
                    |id| {
                        self.layer_pixels
                            .get(&id)
                            .filter(|(w, h, _)| (*w, *h) == (doc.width, doc.height))
                            .map(|(_, _, pixels)| pixels.as_slice())
                    },
                    dirty,
                    buf,
                )
        {
            Self::apply_doc_background_in_rect(buf, doc.width, doc.background_rgba, applied);
            let patch = extract_rgba_patch(buf, doc.width, applied);
            let img = ColorImage::from_rgba_unmultiplied(
                [applied.width() as usize, applied.height() as usize],
                &patch,
            );
            existing.set_partial([applied.x0 as usize, applied.y0 as usize], img, options);
            *cached = key;
            return existing.clone();
        }
        let pixels = self.composite_doc_buffer(doc);
        let image =
            ColorImage::from_rgba_unmultiplied([doc.width as usize, doc.height as usize], &pixels);
        self.doc_display_composite_rgba = Some((doc.id, doc.width, doc.height, pixels));
        match self.doc_display_composite.as_mut() {
            Some((cached, existing)) if cached.0 == doc.id => {
                existing.set(image, options);
                *cached = key;
                existing.clone()
            }
            _ => {
                let created = ctx.load_texture("doc-display-composite", image, options);
                self.doc_display_composite = Some((key, created.clone()));
                created
            }
        }
    }

    /// Lazily builds a 2^shift box-downscaled proxy texture for zoom < 50%, avoiding GPU mipmap
    /// regeneration on `set_partial` while eliminating aliasing shimmer at low zoom levels.
    pub(super) fn doc_display_proxy_texture(
        &mut self,
        ctx: &Context,
        doc: &DocumentTab,
        shift: u32,
    ) -> TextureHandle {
        let shift = shift.clamp(1, 3);
        let key = (
            doc.id,
            self.doc_pixel_revision(doc.id),
            Self::doc_style_key(doc),
            shift,
        );
        if let Some((cached, texture)) = &self.doc_display_proxy
            && *cached == key
        {
            return texture.clone();
        }
        let mut pixels = self.composite_doc_buffer(doc);
        let mut w = doc.width;
        let mut h = doc.height;
        for _ in 0..shift {
            if w < 2 || h < 2 {
                break;
            }
            let (next, nw, nh) = downsample_rgba_box2x(&pixels, w, h);
            pixels = next;
            w = nw;
            h = nh;
        }
        let image = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &pixels);
        let options = Self::canvas_texture_options(egui::TextureFilter::Linear);
        match self.doc_display_proxy.as_mut() {
            Some((cached, existing)) if cached.0 == doc.id => {
                existing.set(image, options);
                *cached = key;
                existing.clone()
            }
            _ => {
                let created = ctx.load_texture("doc-display-proxy", image, options);
                self.doc_display_proxy = Some((key, created.clone()));
                created
            }
        }
    }

    pub(super) fn layer_effect_composite(&self, doc: &DocumentTab) -> Vec<u8> {
        painter_core::engine::layer_effects::composite_with_layer_effects(
            doc.width,
            doc.height,
            &doc.layers,
            |id| {
                self.layer_pixels
                    .get(&id)
                    .filter(|(w, h, _)| (*w, *h) == (doc.width, doc.height))
                    .map(|(_, _, pixels)| pixels.as_slice())
            },
        )
    }

    pub(super) fn layer_effect_texture(
        &mut self,
        ctx: &Context,
        doc: &DocumentTab,
    ) -> TextureHandle {
        use std::hash::{Hash, Hasher};

        // Key by pixel revision instead of hashing every layer buffer: the old key cost ~17 ms
        // per frame for five 2048² layers before the composite even started.
        let mut hash = std::hash::DefaultHasher::new();
        (
            doc.id,
            doc.width,
            doc.height,
            self.canvas_tex_filter,
            self.doc_pixel_revision(doc.id),
            Self::doc_style_key(doc),
        )
            .hash(&mut hash);
        let preview = self.plugins.preview(doc);
        preview.hash(&mut hash);
        let revision = hash.finish();
        if let Some((current, texture)) = &self.mask_composite_texture
            && *current == revision
        {
            return texture.clone();
        }
        let pixels = if let Some((parent, rgba)) = preview {
            let mut layers = doc.layers.clone();
            let index = layers
                .iter()
                .position(|layer| layer.id == parent)
                .unwrap_or(0);
            layers.insert(
                index + 1,
                LayerItem::new_of_kind(u64::MAX, LayerNodeKind::TransparencyMask, "", Some(parent)),
            );
            painter_core::engine::layer_effects::composite_with_layer_effects(
                doc.width,
                doc.height,
                &layers,
                |id| {
                    if id == u64::MAX {
                        Some(rgba)
                    } else {
                        self.layer_pixels
                            .get(&id)
                            .filter(|(w, h, _)| (*w, *h) == (doc.width, doc.height))
                            .map(|(_, _, data)| data.as_slice())
                    }
                },
            )
        } else {
            self.layer_effect_composite(doc)
        };
        let image =
            ColorImage::from_rgba_unmultiplied([doc.width as usize, doc.height as usize], &pixels);
        let options = Self::canvas_texture_options(self.canvas_tex_filter);
        if let Some((current, texture)) = &mut self.mask_composite_texture {
            texture.set(image, options);
            *current = revision;
            texture.clone()
        } else {
            let texture = ctx.load_texture("live-layer-effects", image, options);
            self.mask_composite_texture = Some((revision, texture.clone()));
            texture
        }
    }

    #[allow(clippy::type_complexity)]
    pub(super) fn build_doc_layer_buffers(
        &self,
        doc: &DocumentTab,
    ) -> Vec<(String, bool, u8, BlendMode, Vec<u8>, Option<String>)> {
        if painter_core::engine::layer_effects::has_live_layer_effects(&doc.layers) {
            return vec![(
                doc.title.clone(),
                true,
                100,
                BlendMode::Normal,
                self.layer_effect_composite(doc),
                None,
            )];
        }
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let mut result = Vec::with_capacity(doc.layers.len());
        for layer in &doc.layers {
            if layer.kind.is_group() || layer.kind.is_mask() {
                continue;
            }
            let pixel_src_id = if layer.kind == LayerNodeKind::Clone {
                layer.clone_source_id.unwrap_or(layer.id)
            } else {
                layer.id
            };
            let buf = if layer.kind == LayerNodeKind::Fill
                && let Some(fill) = layer.fill_rgba
            {
                let mut b = vec![0u8; byte_len];
                for px in b.as_chunks_mut::<4>().0 {
                    *px = fill;
                }
                b
            } else if let Some((w, h, pixels)) = self.layer_pixels.get(&pixel_src_id)
                && *w == doc.width
                && *h == doc.height
            {
                pixels.clone()
            } else {
                vec![0u8; byte_len]
            };

            let vector_json = if layer.kind == LayerNodeKind::Vector {
                let items = self
                    .vector_layers
                    .get(&layer.id)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                serde_json::to_string(items).ok()
            } else {
                None
            };

            result.push((
                layer.name.clone(),
                is_layer_effectively_visible(&doc.layers, layer),
                layer.opacity_pct,
                layer.blend_mode,
                buf,
                vector_json,
            ));
        }
        result
    }

    pub(super) fn alloc_vector_item_id(&mut self) -> u64 {
        let id = self.next_vector_item_id;
        self.next_vector_item_id = self.next_vector_item_id.saturating_add(1);
        id
    }

    pub(super) fn apply_doc_background_in_rect(
        rgba: &mut [u8],
        width: u32,
        background_rgba: [u8; 4],
        rect: PixelRect,
    ) {
        let [br, bg, bb, ba] = background_rgba;
        if ba == 0 {
            return;
        }
        let bg_a = f32::from(ba) / 255.0;
        let bg_rgb = [
            f32::from(br) / 255.0,
            f32::from(bg) / 255.0,
            f32::from(bb) / 255.0,
        ];
        let w = width as usize;
        for y in rect.y0..rect.y1 {
            for x in rect.x0..rect.x1 {
                let off = (y as usize * w + x as usize) * 4;
                let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
                if px[3] == 255 {
                    continue;
                }
                if px[3] == 0 {
                    rgba[off..off + 4].copy_from_slice(&[br, bg, bb, ba]);
                    continue;
                }
                let fa = f32::from(px[3]) / 255.0;
                let inv_fa = 1.0 - fa;
                let out_a = fa + bg_a * inv_fa;
                if out_a <= 1e-5 {
                    rgba[off..off + 4].copy_from_slice(&[0, 0, 0, 0]);
                    continue;
                }
                for (c, &bg_c) in bg_rgb.iter().enumerate() {
                    let fg_c = f32::from(px[c]) / 255.0;
                    let out_c = (fg_c * fa + bg_c * bg_a * inv_fa) / out_a;
                    rgba[off + c] = (out_c * 255.0).round().clamp(0.0, 255.0) as u8;
                }
                rgba[off + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    pub(super) fn composite_doc_buffer(&self, doc: &DocumentTab) -> Vec<u8> {
        // Borrow layer buffers directly: the previous version cloned every layer into an owned
        // `Vec<u8>` (via `build_doc_layer_buffers`) just to composite them. Using the shared
        // compositor also respects blend modes, groups and masks, which the flat exporter ignored.
        let mut out = painter_core::engine::layer_effects::composite_with_layer_effects(
            doc.width,
            doc.height,
            &doc.layers,
            |id| {
                self.layer_pixels
                    .get(&id)
                    .filter(|(w, h, _)| (*w, *h) == (doc.width, doc.height))
                    .map(|(_, _, pixels)| pixels.as_slice())
            },
        );
        let [br, bg, bb, ba] = doc.background_rgba;
        if ba > 0 {
            let bg_a = f32::from(ba) / 255.0;
            let bg_rgb = [
                f32::from(br) / 255.0,
                f32::from(bg) / 255.0,
                f32::from(bb) / 255.0,
            ];
            for px in out.as_chunks_mut::<4>().0 {
                // Fast paths: fully opaque foreground layers completely cover the background;
                // fully transparent foreground reveals the document background directly.
                if px[3] == 255 {
                    continue;
                }
                if px[3] == 0 {
                    *px = [br, bg, bb, ba];
                    continue;
                }
                // Standard Porter-Duff "layers (fg) OVER document background (bg)".
                let fa = f32::from(px[3]) / 255.0;
                let inv_fa = 1.0 - fa;
                let out_a = fa + bg_a * inv_fa;
                if out_a <= 1e-5 {
                    *px = [0, 0, 0, 0];
                    continue;
                }
                let inv_out_a = 1.0 / out_a;
                for c in 0..3 {
                    let fc = f32::from(px[c]) / 255.0;
                    let blended = (fc * fa + bg_rgb[c] * bg_a * inv_fa) * inv_out_a;
                    px[c] = (blended * 255.0).round().clamp(0.0, 255.0) as u8;
                }
                px[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
        out
    }

    pub(super) fn sample_canvas_color(
        &mut self,
        doc: &DocumentTab,
        doc_pt: Pos2,
        use_cache: bool,
    ) -> Option<[u8; 3]> {
        let sx = doc_pt.x.floor() as i32;
        let sy = doc_pt.y.floor() as i32;
        if sx < 0 || sy < 0 || (sx as u32) >= doc.width || (sy as u32) >= doc.height {
            return None;
        }
        let radius = self.eyedropper_tool.sample_radius;
        if self.eyedropper_tool.sample_all_layers {
            if use_cache {
                // Key the cache by pixel revision: keying only by document id returned stale
                // colours after an edit in the same session.
                let revision = self.doc_pixel_revision(doc.id);
                let needs_build = self
                    .eyedropper_tool
                    .cached_composite
                    .as_ref()
                    .is_none_or(|(did, rev, _)| *did != doc.id || *rev != revision);
                if needs_build {
                    let comp = self.composite_doc_buffer(doc);
                    self.eyedropper_tool.cached_composite = Some((doc.id, revision, comp));
                }
                if let Some((_, _, comp)) = self.eyedropper_tool.cached_composite.as_ref() {
                    return Some(sample_color_average(
                        comp, doc.width, doc.height, sx as u32, sy as u32, radius,
                    ));
                }
            }
            let comp = self.composite_doc_buffer(doc);
            return Some(sample_color_average(
                &comp, doc.width, doc.height, sx as u32, sy as u32, radius,
            ));
        }

        let active_is_paint = doc
            .layers
            .iter()
            .find(|l| l.id == doc.active_layer_id)
            .is_some_and(|l| l.kind == LayerNodeKind::Paint);
        if active_is_paint
            && let Some((w, h, pixels)) = self.layer_pixels.get(&doc.active_layer_id)
            && *w == doc.width
            && *h == doc.height
        {
            let off = ((sy as usize) * (doc.width as usize) + (sx as usize)) * 4;
            if pixels.get(off + 3).copied().unwrap_or(0) > 0 {
                return Some(sample_color_average(
                    pixels, doc.width, doc.height, sx as u32, sy as u32, radius,
                ));
            }
        }
        let [br, bg, bb, _] = doc.background_rgba;
        Some([br, bg, bb])
    }
}
