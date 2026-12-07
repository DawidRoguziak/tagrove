use media_tagger_core::models::{TagCategory, TagInfo};

use super::{
    black_or_white_over, composite_over, contrast_ratio, pack, readable_text_color,
    relative_luminance, TagStyle, BLACK, WHITE,
};

fn tag(category_id: Option<i64>, text: Option<u32>, bg: Option<u32>) -> TagInfo {
    TagInfo {
        category_id,
        text_color: text,
        bg_color: bg,
        ..TagInfo::plain(1, "cat")
    }
}

fn category(id: i64, text: Option<u32>, bg: Option<u32>) -> TagCategory {
    TagCategory {
        id,
        name: "Pets".into(),
        position: 0,
        text_color: text,
        bg_color: bg,
    }
}

#[test]
fn a_tag_without_colours_or_category_is_themed() {
    let style = TagStyle::resolve(&tag(None, None, None), None);
    assert!(style.is_themed());
    assert_eq!(style, TagStyle::default());
}

#[test]
fn the_tags_colour_wins_over_the_categorys() {
    let pets = category(7, Some(0x1111_11ff), Some(0x2222_22ff));
    let style = TagStyle::resolve(
        &tag(Some(7), Some(0xaaaa_aaff), Some(0xbbbb_bbff)),
        Some(&pets),
    );
    assert_eq!(style.text_color, Some(0xaaaa_aaff));
    assert_eq!(style.bg_color, Some(0xbbbb_bbff));
}

#[test]
fn the_category_supplies_what_the_tag_leaves_unset() {
    let pets = category(7, Some(0x1111_11ff), Some(0x2222_22ff));
    // No colour of its own: both come from the category.
    let style = TagStyle::resolve(&tag(Some(7), None, None), Some(&pets));
    assert_eq!(style.text_color, Some(0x1111_11ff));
    assert_eq!(style.bg_color, Some(0x2222_22ff));
    // Its own text colour over the category's background.
    let bare = category(7, None, Some(0x2222_22ff));
    let style = TagStyle::resolve(&tag(Some(7), Some(0xaaaa_aaff), None), Some(&bare));
    assert_eq!(style.text_color, Some(0xaaaa_aaff));
    assert_eq!(style.bg_color, Some(0x2222_22ff));
    // Only the category's text colour: the tag keeps the theme's background.
    let text_only = category(7, Some(0x1111_11ff), None);
    let style = TagStyle::resolve(&tag(Some(7), None, None), Some(&text_only));
    assert_eq!(style.text_color, Some(0x1111_11ff));
    assert_eq!(style.bg_color, None);
}

#[test]
fn a_tag_with_its_own_background_does_not_inherit_the_categorys_text_colour() {
    // The category's text colour suits the category's background, not this one.
    let pets = category(7, Some(0xffff_ffff), Some(0x2222_22ff));
    let style = TagStyle::resolve(&tag(Some(7), None, Some(0xffee_00ff)), Some(&pets));
    assert_eq!(style.text_color, None);
    assert_eq!(style.bg_color, Some(0xffee_00ff));
    assert!(style.text_is_computed());
    assert_eq!(style.text_over(0xffff_ffff, WHITE, BLACK), Some(BLACK));
    // Its own text colour still wins, and so does a tag without a category.
    let style = TagStyle::resolve(
        &tag(Some(7), Some(0xaaaa_aaff), Some(0xffee_00ff)),
        Some(&pets),
    );
    assert_eq!(style.text_color, Some(0xaaaa_aaff));
    assert!(!style.text_is_computed());
    assert!(TagStyle::resolve(&tag(None, None, Some(0xffee_00ff)), None).text_is_computed());
    assert!(!TagStyle::default().text_is_computed());
}

#[test]
fn a_category_that_is_not_the_tags_is_ignored() {
    let pets = category(7, Some(0x1111_11ff), Some(0x2222_22ff));
    assert!(TagStyle::resolve(&tag(None, None, None), Some(&pets)).is_themed());
    assert!(TagStyle::resolve(&tag(Some(8), None, None), Some(&pets)).is_themed());
}

#[test]
fn compositing_blends_by_alpha_and_ignores_the_surfaces_alpha() {
    assert_eq!(composite_over(0xff00_00ff, 0x0000_ffff), [255, 0, 0]);
    assert_eq!(composite_over(0xff00_0000, 0x0000_ff12), [0, 0, 255]);
    assert_eq!(composite_over(0xff00_0080, 0x0000_ffff), [128, 0, 127]);
}

#[test]
fn luminance_and_contrast_follow_wcag() {
    assert!((relative_luminance([0, 0, 0])).abs() < 1e-9);
    assert!((relative_luminance([255, 255, 255]) - 1.0).abs() < 1e-9);
    let ratio = contrast_ratio(
        relative_luminance([255, 255, 255]),
        relative_luminance([0, 0, 0]),
    );
    assert!((ratio - 21.0).abs() < 1e-9);
    assert!((contrast_ratio(0.2, 0.2) - 1.0).abs() < 1e-9);
    assert_eq!(contrast_ratio(0.1, 0.9), contrast_ratio(0.9, 0.1));
}

#[test]
fn text_is_picked_for_the_background_over_the_surface() {
    assert_eq!(black_or_white_over(0x0000_00ff, 0xffff_ffff), WHITE);
    assert_eq!(black_or_white_over(0xffff_ffff, 0x0000_00ff), BLACK);
    assert_eq!(black_or_white_over(0xffe0_00ff, 0x0000_00ff), BLACK);
    assert_eq!(black_or_white_over(0x1020_60ff, 0xffff_ffff), WHITE);
}

#[test]
fn a_translucent_background_takes_the_surfaces_part_in() {
    // The same 25 % black is nearly the light surface, or nearly the dark one.
    assert_eq!(black_or_white_over(0x0000_0040, 0xffff_ffff), BLACK);
    assert_eq!(black_or_white_over(0x0000_0040, 0x0000_00ff), WHITE);
    // A fully transparent background is the surface itself.
    assert_eq!(black_or_white_over(0xff00_0000, 0x1010_10ff), WHITE);
}

#[test]
fn the_candidates_are_the_callers() {
    let light = 0xf0f0_f0ff;
    let dark = 0x1010_10ff;
    assert_eq!(
        readable_text_color(0x0000_00ff, 0xffff_ffff, light, dark),
        light
    );
    assert_eq!(
        readable_text_color(0xffff_ffff, 0xffff_ffff, light, dark),
        dark
    );
    // A tie keeps the dark candidate.
    assert_eq!(
        readable_text_color(0x8080_80ff, 0xffff_ffff, dark, dark),
        dark
    );
}

#[test]
fn text_over_prefers_the_resolved_colour_then_the_computed_one() {
    let surface = 0xffff_ffff;
    let both = TagStyle {
        text_color: Some(0x1234_56ff),
        bg_color: Some(0x0000_00ff),
    };
    assert_eq!(both.text_over(surface, WHITE, BLACK), Some(0x1234_56ff));
    let bg_only = TagStyle {
        text_color: None,
        bg_color: Some(0x0000_00ff),
    };
    assert_eq!(bg_only.text_over(surface, WHITE, BLACK), Some(WHITE));
    let text_only = TagStyle {
        text_color: Some(0x1234_56ff),
        bg_color: None,
    };
    assert_eq!(
        text_only.text_over(surface, WHITE, BLACK),
        Some(0x1234_56ff)
    );
    assert_eq!(TagStyle::default().text_over(surface, WHITE, BLACK), None);
}

#[test]
fn a_style_with_only_one_colour_is_not_themed() {
    let only_background = TagStyle {
        text_color: None,
        bg_color: Some(0x3366_99ff),
    };
    let only_text = TagStyle {
        text_color: Some(0xffff_ffff),
        bg_color: None,
    };
    assert!(!only_background.is_themed());
    assert!(!only_text.is_themed());
}

#[test]
fn a_dark_channel_is_scaled_linearly_for_the_luminance() {
    // 10 / 255 is below the sRGB knee, so the linear segment value / 12.92 applies.
    let expected = 10.0 / 255.0 / 12.92;
    assert!((relative_luminance([10, 10, 10]) - expected).abs() < 1e-6);
}

#[test]
fn a_tie_between_the_candidates_keeps_dark() {
    // Both candidates are fully transparent: each is seen as the ground itself.
    let light = 0x1111_1100;
    let dark = 0x2222_2200;
    assert_eq!(
        readable_text_color(0x3366_99ff, 0xffff_ffff, light, dark),
        dark
    );
}

#[test]
fn pack_makes_an_opaque_colour_from_red_green_and_blue() {
    assert_eq!(pack([0x12, 0x34, 0x56]), 0x1234_56ff);
    assert_eq!(pack([0, 0, 0]), BLACK);
    assert_eq!(pack([0xff, 0xff, 0xff]), WHITE);
}

#[test]
fn translucent_candidates_are_judged_over_the_composited_ground() {
    // Over the grey ground 0x80 the half-transparent white is seen as 0xc0 and the
    // faint black as 0x70: white has the higher contrast.
    let light = 0xffff_ff80;
    let dark = 0x0000_0020;
    assert_eq!(readable_text_color(0x8080_80ff, WHITE, light, dark), light);
    // Over a white ground the same pair flips: the faint black is seen as about 0xdf and
    // the half-transparent white is the ground itself.
    assert_eq!(readable_text_color(WHITE, BLACK, light, dark), dark);
}
