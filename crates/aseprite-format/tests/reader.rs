use aseprite_format::*;

#[test]
fn rejects_truncated_files_and_invalid_lengths() {
    let mut b = SpriteBuilder::new(32, 32, ColorMode::Rgba);
    let layer = b.add_layer(LayerSpec::image("Arte"));
    let frame = b.add_frame(100);
    b.add_compressed_cel(frame, layer, 0, 0, 1, 1, 255, 0, &[255; 4]);
    let bytes = b.build();
    for end in 0..bytes.len() {
        assert!(
            SpriteFile::from_bytes(&bytes[..end]).is_err(),
            "corte {end}"
        );
    }
    for (offset, value) in [(128, 15u32), (140, 3), (144, 5), (144, u32::MAX)] {
        let mut invalid = bytes.clone();
        invalid[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        assert!(SpriteFile::from_bytes(&invalid).is_err(), "campo {offset}");
    }
    let mut missing_checksum = bytes;
    missing_checksum.pop();
    let len = missing_checksum.len() as u32;
    let second = 144 + u32::from_le_bytes(missing_checksum[144..148].try_into().unwrap());
    for (offset, size) in [(0, len), (128, len - 128), (second as usize, len - second)] {
        missing_checksum[offset..offset + 4].copy_from_slice(&size.to_le_bytes());
    }
    assert!(SpriteFile::from_bytes(&missing_checksum).is_err());
}

#[test]
fn checks_pixel_counts_before_rendering() {
    for pixels in [vec![0; 3], vec![0; 5]] {
        let mut b = SpriteBuilder::new(32, 32, ColorMode::Rgba);
        let l = b.add_layer(LayerSpec::image("Arte"));
        let f = b.add_frame(100);
        b.add_compressed_cel(f, l, 0, 0, 1, 1, 255, 0, &pixels);
        assert!(SpriteFile::from_bytes(&b.build()).is_err());
    }
    for size in [0, u16::MAX] {
        let b = SpriteBuilder::new(size, size, ColorMode::Indexed);
        assert!(SpriteFile::from_bytes(&b.build()).is_err());
    }
    let mut b = SpriteBuilder::new(32, 32, ColorMode::Rgba);
    let l = b.add_layer(LayerSpec::image("Arte"));
    let f = b.add_frame(100);
    b.add_linked_cel(f, l, 0, 0, 255, 0);
    assert!(SpriteFile::from_bytes(&b.build()).is_err());
}

#[test]
fn grayscale_and_region_limits() {
    let mut b = SpriteBuilder::new(32, 32, ColorMode::Grayscale);
    let l = b.add_layer(LayerSpec::image("Luz"));
    let f = b.add_frame(47);
    b.add_compressed_cel(f, l, 2, 3, 1, 1, 255, 0, &[91, 128]);
    let sprite = SpriteFile::from_bytes(&b.build()).unwrap();
    assert_eq!(
        sprite.render_frame(1, None).unwrap().get(2, 3),
        Rgba::new(91, 91, 91, 128)
    );
    for r in [Rect::new(0, 0, 65, 64), Rect::new(i32::MAX, 0, 2, 1)] {
        assert!(
            sprite
                .read_pixels(1, None, false, Some(r), PixelReadFormat::Rgba)
                .is_err()
        );
    }
    assert!(parse_frame_selection("0", 1, 16).is_err());
    assert!(parse_frame_selection("1-17", 17, 16).is_err());
    assert!(
        sprite
            .render_contact_sheet(&ContactSheetOptions {
                scale: 65,
                ..Default::default()
            })
            .is_err()
    );
}

#[test]
fn timeline_and_unique_layer_paths() {
    let mut b = SpriteBuilder::new(32, 32, ColorMode::Rgba);
    b.add_layer(LayerSpec::group("A"));
    let layer = b.add_layer(LayerSpec::image("Pieza").with_child_level(1));
    b.add_layer(LayerSpec::group("B"));
    b.add_layer(LayerSpec::image("Pieza").with_child_level(1));
    b.add_tag("Ciclo", 1, 8, TagDirection::Reverse);
    b.add_slice("Eje", 1, 0, 0, 4, 4, Some((2, 2)));
    for i in 0..8 {
        let f = b.add_frame(100);
        if i == 0 || i == 4 {
            b.add_compressed_cel(f, layer, i, 1, 1, 1, 255, 0, &[255; 4]);
        } else {
            b.add_linked_cel(f, layer, i, 1, 255, if i < 4 { 0 } else { 4 });
        }
    }
    let sprite = SpriteFile::from_bytes(&b.build()).unwrap();
    assert!(sprite.render_frame(1, Some("Pieza")).is_err());
    assert_eq!(
        sprite.render_frame(8, Some("A/Pieza")).unwrap().get(7, 1),
        Rgba::new(255, 255, 255, 255)
    );
    let info = sprite.info_report(false, "", None).unwrap();
    assert_eq!(info.durations_ms, vec![100; 8]);
    assert_eq!(info.slices[0].keys[0].pivot, Some((2, 2)));
    assert!(info.layers[layer as usize].editable);
    assert_eq!(info.tags[0].direction, TagDirection::Reverse.as_str());
    let audit = sprite
        .audit_animation(&AuditAnimationOptions {
            report_cels: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(audit.cels[1].cels[0].linked_frame, Some(1));
    assert_eq!(audit.cels[4].cels[0].linked_frame, None);
    assert_eq!(audit.cels[7].cels[0].linked_frame, Some(5));
}

#[test]
fn group_opacity_requires_header_flag() {
    let mut b = SpriteBuilder::new(1, 1, ColorMode::Rgba);
    b.add_layer(LayerSpec::group("Guías").with_opacity(0));
    let l = b.add_layer(LayerSpec::image("Cola").with_child_level(1));
    let f = b.add_frame(100);
    b.add_compressed_cel(f, l, 0, 0, 1, 1, 255, 0, &[255; 4]);
    let mut bytes = b.build();
    for (flags, a) in [(1, 255), (3, 0)] {
        bytes[14] = flags;
        let sprite = SpriteFile::from_bytes(&bytes).unwrap();
        assert_eq!(sprite.render_frame(1, None).unwrap().get(0, 0).a, a);
    }
}
