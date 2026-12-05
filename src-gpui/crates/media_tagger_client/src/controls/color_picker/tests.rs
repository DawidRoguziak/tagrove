use super::*;

fn picker(value: u32) -> ColorPicker {
    ColorPicker::new(Some(value))
}

#[test]
fn every_colour_of_a_grid_of_the_rgb_cube_survives_hsv() {
    for r in (0..=255u16).step_by(3) {
        for g in (0..=255u16).step_by(3) {
            for b in (0..=255u16).step_by(3) {
                let rgb = [r as u8, g as u8, b as u8];
                assert_eq!(Hsv::from_rgb(rgb).to_rgb(), rgb, "{rgb:?}");
            }
        }
    }
    for rgb in [
        [255, 255, 255],
        [0, 0, 0],
        [255, 0, 0],
        [1, 0, 0],
        [254, 255, 255],
    ] {
        assert_eq!(Hsv::from_rgb(rgb).to_rgb(), rgb, "{rgb:?}");
    }
}

#[test]
fn the_primaries_have_the_known_hues() {
    let hsv = |rgb| Hsv::from_rgb(rgb);
    assert_eq!(hsv([255, 0, 0]).hue, 0.0);
    assert_eq!(hsv([255, 255, 0]).hue, 60.0);
    assert_eq!(hsv([0, 255, 0]).hue, 120.0);
    assert_eq!(hsv([0, 255, 255]).hue, 180.0);
    assert_eq!(hsv([0, 0, 255]).hue, 240.0);
    assert_eq!(hsv([255, 0, 255]).hue, 300.0);
    let grey = hsv([128, 128, 128]);
    assert_eq!((grey.hue, grey.saturation), (0.0, 0.0));
    assert_eq!(hsv([0, 0, 0]).value, 0.0);
    // 360 degrees is red again.
    let wrapped = Hsv {
        hue: 360.0,
        saturation: 1.0,
        value: 1.0,
    };
    assert_eq!(wrapped.to_rgb(), [255, 0, 0]);
}

#[test]
fn the_hue_track_is_the_six_pure_hues_and_red_again() {
    let stops = hue_stops().map(|stop| (stop.r, stop.g, stop.b));
    assert_eq!(
        stops,
        [
            (255, 0, 0),
            (255, 255, 0),
            (0, 255, 0),
            (0, 255, 255),
            (0, 0, 255),
            (255, 0, 255),
            (255, 0, 0),
        ]
    );
}

#[test]
fn a_colour_packs_and_formats() {
    assert_eq!(pack([0x12, 0x34, 0x56], 0x78), 0x1234_5678);
    assert_eq!(unpack(0x1234_5678), ([0x12, 0x34, 0x56], 0x78));
    assert_eq!(format_hex(0x1234_5678), "#12345678");
    assert_eq!(format_hex(0x0000_00ff), "#000000ff");
    assert_eq!(format_hex(0xabcd_ef01), "#abcdef01");
}

#[test]
fn hex_reads_six_and_eight_digits() {
    assert_eq!(parse_hex("#12ab34"), Ok(0x12ab_34ff));
    assert_eq!(parse_hex("12AB34"), Ok(0x12ab_34ff));
    assert_eq!(parse_hex("#12ab3480"), Ok(0x12ab_3480));
    assert_eq!(parse_hex("  #FFFFFF00 "), Ok(0xffff_ff00));
    assert_eq!(parse_hex("#000000"), Ok(0x0000_00ff));
    for value in [0x0000_0000, 0xffff_ffff, 0x1234_5678, 0x00ff_00cc] {
        assert_eq!(parse_hex(&format_hex(value)), Ok(value));
    }
}

#[test]
fn hex_refuses_what_is_not_a_colour() {
    assert_eq!(parse_hex(""), Err(HexError::Length));
    assert_eq!(parse_hex("#"), Err(HexError::Length));
    assert_eq!(parse_hex("#fff"), Err(HexError::Length));
    assert_eq!(parse_hex("#12345"), Err(HexError::Length));
    assert_eq!(parse_hex("#1234567"), Err(HexError::Length));
    assert_eq!(parse_hex("#123456789"), Err(HexError::Length));
    assert_eq!(parse_hex("#12345g"), Err(HexError::NotHex));
    assert_eq!(parse_hex("##12345"), Err(HexError::NotHex));
    assert_eq!(parse_hex("+1234567"), Err(HexError::NotHex));
    // Six bytes, not six characters.
    assert_eq!(parse_hex("#12345é"), Err(HexError::Length));
    assert_eq!(parse_hex("#12 456"), Err(HexError::NotHex));
}

#[test]
fn a_new_picker_shows_its_value_or_the_default() {
    let none = ColorPicker::new(None);
    assert!(none.is_default());
    assert_eq!(none.value(), None);
    assert_eq!(none.hex_text(), "");
    assert_eq!(none.alpha(), 0xff);
    assert_eq!(none.color(), PRESETS[7], "the controls rest on a swatch");

    let colour = picker(0x12ab_3480);
    assert!(!colour.is_default());
    assert_eq!(colour.value(), Some(0x12ab_3480));
    assert_eq!(colour.alpha(), 0x80);
    assert_eq!(colour.hex_text(), "#12ab3480");
}

#[test]
fn every_colour_comes_back_as_it_went_in() {
    for value in [
        0x0000_0000,
        0xffff_ffff,
        0x1234_5678,
        0x00ff_00cc,
        0x80_80_80_01,
    ] {
        assert_eq!(picker(value).value(), Some(value));
    }
}

#[test]
fn an_edit_leaves_the_default_and_starts_from_the_working_colour() {
    let mut picker = ColorPicker::new(None);
    let working = picker.color();
    assert!(picker.set_alpha(128.0), "the choice changed from None");
    assert_eq!(picker.value(), Some(pack(unpack(working).0, 128)));
    assert!(!picker.set_alpha(128.0), "the same value changes nothing");

    let mut picker = ColorPicker::new(None);
    assert!(picker.set_hue(120.0));
    assert!(!picker.is_default());
    assert_eq!(picker.hue(), 120.0);
}

#[test]
fn the_default_can_be_chosen_again_and_the_colour_comes_back() {
    let mut picker = picker(0x22c5_5eff);
    assert!(picker.choose_default());
    assert_eq!(picker.value(), None);
    assert!(!picker.choose_default(), "already the default");
    assert!(picker.set_value(Some(0x22c5_5eff)));
    assert_eq!(picker.value(), Some(0x22c5_5eff));
}

#[test]
fn values_are_clamped() {
    let mut picker = picker(0x6366_f1ff);
    picker.set_hue(500.0);
    assert_eq!(picker.hue(), HUE_MAX);
    picker.set_hue(-3.0);
    assert_eq!(picker.hue(), 0.0);
    picker.set_hue(f64::NAN);
    assert_eq!(picker.hue(), 0.0);
    picker.set_saturation_brightness(2.0, -1.0);
    assert_eq!((picker.saturation(), picker.brightness()), (1.0, 0.0));
    picker.set_saturation_brightness(f64::INFINITY, f64::NAN);
    assert_eq!((picker.saturation(), picker.brightness()), (0.0, 0.0));
    picker.set_alpha(999.0);
    assert_eq!(picker.alpha(), 255);
    picker.set_alpha(-5.0);
    assert_eq!(picker.alpha(), 0);
    picker.set_alpha(f64::NAN);
    assert_eq!(picker.alpha(), 0);
    picker.set_alpha(127.6);
    assert_eq!(picker.alpha(), 128);
}

#[test]
fn a_grey_or_black_colour_keeps_the_hue_the_picker_had() {
    let mut picker = picker(0x3b82_f6ff);
    let hue = picker.hue();
    assert!(hue > 200.0 && hue < 230.0, "a blue: {hue}");
    picker.set_value(Some(0x8080_80ff));
    assert_eq!(picker.hue(), hue);
    picker.set_value(Some(0x0000_00ff));
    assert_eq!(picker.hue(), hue);
    picker.set_value(Some(0xff00_00ff));
    assert_eq!(picker.hue(), 0.0, "a colour with a hue takes it");
    // Dragging the field to its grey edge and back keeps the hue.
    let mut picker = ColorPicker::new(Some(0x00ff_00ff));
    picker.set_saturation_brightness(0.0, 0.5);
    assert_eq!(picker.hue(), 120.0);
    picker.set_saturation_brightness(1.0, 1.0);
    assert_eq!(picker.value(), Some(0x00ff_00ff));
}

#[test]
fn the_field_keys_move_by_whole_percents() {
    let mut picker = picker(0x00ff_00ff);
    picker.set_saturation_brightness(0.5, 0.5);
    for (key, saturation, brightness) in [
        (FieldKey::Right, 0.51, 0.5),
        (FieldKey::Left, 0.5, 0.5),
        (FieldKey::Up, 0.5, 0.51),
        (FieldKey::Down, 0.5, 0.5),
        (FieldKey::PageUp, 0.5, 0.6),
        (FieldKey::PageDown, 0.5, 0.5),
        (FieldKey::Home, 0.0, 0.5),
        (FieldKey::End, 1.0, 0.5),
    ] {
        picker.field_key(key);
        assert_eq!(picker.saturation(), saturation, "{key:?}");
        assert_eq!(picker.brightness(), brightness, "{key:?}");
    }
    // Many presses do not drift off the percent grid.
    picker.set_saturation_brightness(0.0, 0.0);
    for _ in 0..37 {
        picker.field_key(FieldKey::Right);
    }
    assert_eq!(picker.saturation(), 0.37);
}

#[test]
fn the_field_keys_stop_at_the_ends() {
    let mut picker = picker(0x00ff_00ff);
    picker.set_saturation_brightness(1.0, 1.0);
    assert!(!picker.field_key(FieldKey::Right));
    assert!(!picker.field_key(FieldKey::Up));
    assert!(!picker.field_key(FieldKey::PageUp));
    assert!(!picker.field_key(FieldKey::End));
    assert_eq!(picker.value(), Some(0x00ff_00ff));
    picker.set_saturation_brightness(0.0, 0.0);
    assert!(!picker.field_key(FieldKey::Left));
    assert!(!picker.field_key(FieldKey::Down));
    assert!(!picker.field_key(FieldKey::PageDown));
    assert!(!picker.field_key(FieldKey::Home));
    assert_eq!((picker.saturation(), picker.brightness()), (0.0, 0.0));
}

#[test]
fn a_key_on_the_field_leaves_the_default() {
    let mut picker = ColorPicker::new(None);
    assert!(picker.field_key(FieldKey::Right));
    assert!(!picker.is_default());
}

#[test]
fn applying_hex_sets_the_colour_or_changes_nothing() {
    let mut picker = ColorPicker::new(None);
    assert_eq!(picker.apply_hex("#ff8000"), Ok(true));
    assert_eq!(picker.value(), Some(0xff80_00ff));
    assert_eq!(picker.apply_hex("FF800080"), Ok(true));
    assert_eq!(picker.value(), Some(0xff80_0080));
    assert_eq!(picker.apply_hex("#ff800080"), Ok(false), "the same colour");

    assert_eq!(picker.apply_hex("#nope"), Err(HexError::Length));
    assert_eq!(picker.apply_hex("#gg0000"), Err(HexError::NotHex));
    assert_eq!(
        picker.value(),
        Some(0xff80_0080),
        "a failed apply changes nothing"
    );

    assert_eq!(
        picker.apply_hex("  "),
        Ok(true),
        "an empty field is the default"
    );
    assert_eq!(picker.value(), None);
    assert_eq!(picker.apply_hex(""), Ok(false));
}

#[test]
fn the_presets_are_opaque_distinct_and_a_picker_finds_them() {
    assert_eq!(PRESETS.len(), 16);
    for (index, preset) in PRESETS.iter().enumerate() {
        assert_eq!(unpack(*preset).1, 0xff, "{index}");
        assert_eq!(PRESETS.iter().filter(|other| *other == preset).count(), 1);
        assert_eq!(picker(*preset).preset(), Some(index));
    }
    assert_eq!(ColorPicker::new(None).preset(), None);
    assert_eq!(picker(0x0102_03ff).preset(), None);
    assert_eq!(
        picker(0x3b82_f680).preset(),
        None,
        "a translucent blue is not the swatch"
    );
}

#[test]
fn a_swatch_sets_the_colour_and_keeps_the_alpha() {
    let mut picker = picker(0x0102_0340);
    assert!(picker.choose_preset(0));
    assert_eq!(picker.value(), Some(0xef44_4440));
    assert!(!picker.choose_preset(0));
    assert!(!picker.choose_preset(PRESETS.len()), "no such swatch");

    let mut picker = ColorPicker::new(None);
    assert!(picker.choose_preset(15));
    assert_eq!(picker.value(), Some(0x0000_00ff));
}

#[test]
fn the_hue_and_the_pure_colour_follow_each_other() {
    let mut picker = picker(0x1234_56ff);
    picker.set_hue(0.0);
    assert_eq!(picker.hue_color(), Rgba::hex(0xff0000));
    picker.set_hue(240.0);
    assert_eq!(picker.hue_color(), Rgba::hex(0x0000ff));
    picker.set_alpha(10.0);
    assert_eq!(picker.opaque().a, 0xff, "the opaque colour has no alpha");
}

#[test]
fn the_sliders_cover_the_hue_and_the_alpha_byte() {
    assert_eq!(
        (hue_range().min, hue_range().max, hue_range().step),
        (0.0, 360.0, 1.0)
    );
    assert_eq!(alpha_range().max, 255.0);
    assert_eq!(alpha_range().value_at(0.5), 128.0);
}

#[test]
fn the_checkerboard_has_two_distinct_greys() {
    assert_ne!(CHECKER_LIGHT, CHECKER_DARK);
    const { assert!(CHECKER_LIGHT.r > CHECKER_DARK.r) };
    const { assert!(CHECKER_CELL > 0.0) };
}

#[test]
fn every_text_comes_from_the_locale_files_of_every_language() {
    use crate::i18n::{I18n, Language, Params};
    for language in Language::ALL {
        let i18n = I18n::new(language);
        for key in KEYS {
            let text = i18n.resolve(key, &Params::new());
            assert!(
                text.is_some_and(|text| !text.is_empty()),
                "{language:?}: {key}"
            );
        }
        let texts = ColorPickerTexts::new(&i18n);
        assert_eq!(texts.swatch.len(), PRESETS.len());
        for (name, preset) in texts.swatch.iter().zip(PRESETS) {
            assert!(name.contains(&format_hex(preset)), "{language:?}: {name}");
            assert!(!name.contains("{{"), "{language:?}: {name}");
        }
        let value = texts.field_value(0.5, 0.25);
        assert!(!value.contains("{{"), "{language:?}: {value}");
        assert!(
            value.contains("50") && value.contains("25"),
            "{language:?}: {value}"
        );
    }
    let english = ColorPickerTexts::new(&I18n::new(Language::En));
    assert_eq!(english.default_choice, "Default (theme)");
    assert_eq!(english.swatch[12], "Color #ffffffff");
    assert_eq!(
        english.field_value(0.504, 1.0),
        "Saturation 50%, brightness 100%"
    );
}
