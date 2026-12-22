use gpui::{FontWeight, Hsla, SharedString};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CommandPaletteSize {
    Small,
    #[default]
    Medium,
    Large,
    ExtraLarge,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CommandPaletteMetrics {
    pub search_font: f32,
    pub title_font: f32,
    pub subtitle_font: f32,
    pub shortcut_font: f32,
    pub row_padding: f32,
    pub row_text_spacing: f32,
    pub row_spacing: f32,
    pub row_content_spacing: f32,
    pub row_corner_radius: f32,
    pub search_horizontal_padding: f32,
    pub search_vertical_padding: f32,
    pub search_corner_radius: f32,
    pub search_min_height: f32,
    pub icon_spacing: f32,
    pub outer_padding: f32,
    pub list_padding: f32,
}

impl CommandPaletteSize {
    pub(crate) fn metrics(self) -> CommandPaletteMetrics {
        match self {
            Self::Small => CommandPaletteMetrics {
                search_font: 14.0,
                title_font: 11.0,
                subtitle_font: 9.0,
                shortcut_font: 10.0,
                row_padding: 9.0,
                row_text_spacing: 3.0,
                row_spacing: 2.0,
                row_content_spacing: 10.0,
                row_corner_radius: 5.0,
                search_horizontal_padding: 10.0,
                search_vertical_padding: 8.0,
                search_corner_radius: 9.0,
                search_min_height: 20.0,
                icon_spacing: 7.0,
                outer_padding: 10.0,
                list_padding: 7.0,
            },
            Self::Medium => CommandPaletteMetrics {
                search_font: 16.0,
                title_font: 13.0,
                subtitle_font: 10.0,
                shortcut_font: 12.0,
                row_padding: 10.0,
                row_text_spacing: 3.0,
                row_spacing: 2.0,
                row_content_spacing: 12.0,
                row_corner_radius: 6.0,
                search_horizontal_padding: 12.0,
                search_vertical_padding: 9.0,
                search_corner_radius: 10.0,
                search_min_height: 24.0,
                icon_spacing: 8.0,
                outer_padding: 12.0,
                list_padding: 8.0,
            },
            Self::Large => CommandPaletteMetrics {
                search_font: 18.0,
                title_font: 15.0,
                subtitle_font: 12.0,
                shortcut_font: 14.0,
                row_padding: 12.0,
                row_text_spacing: 3.0,
                row_spacing: 2.0,
                row_content_spacing: 14.0,
                row_corner_radius: 7.0,
                search_horizontal_padding: 14.0,
                search_vertical_padding: 10.0,
                search_corner_radius: 12.0,
                search_min_height: 28.0,
                icon_spacing: 9.0,
                outer_padding: 14.0,
                list_padding: 9.0,
            },
            Self::ExtraLarge => CommandPaletteMetrics {
                search_font: 21.0,
                title_font: 17.0,
                subtitle_font: 13.0,
                shortcut_font: 15.0,
                row_padding: 13.0,
                row_text_spacing: 4.0,
                row_spacing: 3.0,
                row_content_spacing: 16.0,
                row_corner_radius: 8.0,
                search_horizontal_padding: 16.0,
                search_vertical_padding: 12.0,
                search_corner_radius: 13.0,
                search_min_height: 31.0,
                icon_spacing: 10.0,
                outer_padding: 16.0,
                list_padding: 10.0,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CommandPaletteFontFace {
    System { weight: FontWeight },
    Monospaced { weight: FontWeight },
    Named(SharedString),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct CommandPaletteFont {
    pub face: Option<CommandPaletteFontFace>,
    size: Option<f32>,
}

impl CommandPaletteFont {
    pub fn new(face: Option<CommandPaletteFontFace>, size: Option<f32>) -> Self {
        Self {
            face,
            size: sanitize_size(size),
        }
    }

    pub fn with_face(mut self, face: CommandPaletteFontFace) -> Self {
        self.face = Some(face);
        self
    }

    pub fn with_size(mut self, size: f32) -> Self {
        self.size = sanitize_size(Some(size));
        self
    }

    pub fn size(&self) -> Option<f32> {
        self.size
    }

    pub fn set_size(&mut self, size: Option<f32>) {
        self.size = sanitize_size(size);
    }

    pub(crate) fn resolved_size(&self, default: f32) -> f32 {
        self.size.unwrap_or(default)
    }

    pub(crate) fn resolved_weight(&self) -> FontWeight {
        match &self.face {
            Some(CommandPaletteFontFace::System { weight })
            | Some(CommandPaletteFontFace::Monospaced { weight }) => *weight,
            Some(CommandPaletteFontFace::Named(_)) | None => FontWeight::NORMAL,
        }
    }

    pub(crate) fn resolved_family(
        &self,
        default_proportional: &SharedString,
        default_mono: &SharedString,
        slot_is_mono: bool,
    ) -> SharedString {
        match &self.face {
            Some(CommandPaletteFontFace::System { .. }) => default_proportional.clone(),
            Some(CommandPaletteFontFace::Monospaced { .. }) => default_mono.clone(),
            Some(CommandPaletteFontFace::Named(name)) => name.clone(),
            None => {
                if slot_is_mono {
                    default_mono.clone()
                } else {
                    default_proportional.clone()
                }
            }
        }
    }
}

fn sanitize_size(size: Option<f32>) -> Option<f32> {
    size.filter(|value| value.is_finite() && *value > 0.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CommandShortcutStyle {
    #[default]
    Compact,
    Text,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CommandPaletteAppearance {
    pub size: CommandPaletteSize,
    pub search_font: CommandPaletteFont,
    pub title_font: CommandPaletteFont,
    pub subtitle_font: CommandPaletteFont,
    pub shortcut_font: CommandPaletteFont,
    pub shortcut_style: Option<CommandShortcutStyle>,
    pub text_color: Option<Hsla>,
    pub secondary_text_color: Option<Hsla>,
    pub selection_color: Option<Hsla>,
    pub background_color: Option<Hsla>,
}

impl Default for CommandPaletteAppearance {
    fn default() -> Self {
        Self {
            size: CommandPaletteSize::default(),
            search_font: CommandPaletteFont::default(),
            title_font: CommandPaletteFont::default(),
            subtitle_font: CommandPaletteFont::default(),
            shortcut_font: CommandPaletteFont::default(),
            shortcut_style: Some(CommandShortcutStyle::Compact),
            text_color: None,
            secondary_text_color: None,
            selection_color: None,
            background_color: None,
        }
    }
}

impl CommandPaletteAppearance {
    pub(crate) fn metrics(&self) -> CommandPaletteMetrics {
        self.size.metrics()
    }

    pub fn search_icon_size(&self) -> f32 {
        let search_size = self.search_font.resolved_size(self.metrics().search_font);
        (search_size * 13.0 / 16.0).round()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_metrics_scale_monotonically_from_small_to_extra_large() {
        let s = CommandPaletteSize::Small.metrics();
        let m = CommandPaletteSize::Medium.metrics();
        let l = CommandPaletteSize::Large.metrics();
        let xl = CommandPaletteSize::ExtraLarge.metrics();

        assert!(
            s.search_font < m.search_font
                && m.search_font < l.search_font
                && l.search_font < xl.search_font
        );
        assert!(
            s.title_font < m.title_font
                && m.title_font < l.title_font
                && l.title_font < xl.title_font
        );
        assert!(
            s.outer_padding < m.outer_padding
                && m.outer_padding < l.outer_padding
                && l.outer_padding < xl.outer_padding
        );
    }

    #[test]
    fn font_sanitizes_invalid_sizes_and_computes_icon_size() {
        let mut font = CommandPaletteFont::new(None, Some(f32::NAN));
        assert_eq!(font.size(), None);
        font.set_size(Some(-4.0));
        assert_eq!(font.size(), None);
        font.set_size(Some(f32::INFINITY));
        assert_eq!(font.size(), None);
        font.set_size(Some(0.0));
        assert_eq!(font.size(), None);
        font.set_size(Some(18.0));
        assert_eq!(font.size(), Some(18.0));

        let appearance = CommandPaletteAppearance {
            search_font: font,
            ..CommandPaletteAppearance::default()
        };
        assert_eq!(appearance.search_icon_size(), 15.0);
    }
}
