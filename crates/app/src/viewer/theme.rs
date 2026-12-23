//! What the page looks like: its typography (from the reading settings), its colours (page
//! themes), and the images and room blocks are drawn with.

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use reliure_core::settings::ViewerSettings;

/// What was clicked in the text.
#[derive(Clone)]
pub enum Clicked {
    /// A link: its `href` as written, and whether it calls a note.
    Link { href: String, noteref: bool },
    /// A marked passage that carries a note (a KOReader highlight).
    Note(SharedString),
}

/// Called when a link or an annotated passage is clicked.
pub type OnLink = std::rc::Rc<dyn Fn(Clicked, &mut Window, &mut App)>;

/// Typography of the page, from the reading settings.
#[derive(Debug, Clone, PartialEq)]
pub struct PageStyle {
    pub font_family: SharedString,
    pub mono_family: SharedString,
    pub font_size: f32,
    /// Multiple of the font size.
    pub line_height: f32,
    /// Space after a paragraph, multiple of the font size.
    pub paragraph_spacing: f32,
    /// Widest text column.
    pub column_width: f32,
    /// Indent the first line of paragraphs.
    pub indent: bool,
    /// Follow the publisher's styles (alignment, margins, indents, bold and italic).
    pub publisher: bool,
}

/// An image of the chapter, ready to draw; its size in pixels.
#[derive(Clone)]
pub struct Picture {
    pub image: Arc<Image>,
    pub width: f32,
    pub height: f32,
}

/// The images of the chapter by `src` as written.
pub type Pictures = Arc<HashMap<String, Picture>>;

/// The room blocks are laid out in: an image is never wider than the column nor taller
/// than the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub column: f32,
    pub page_height: f32,
}

impl PageStyle {
    pub fn new(settings: &ViewerSettings, cx: &App) -> PageStyle {
        let theme = cx.theme();
        PageStyle {
            font_family: if settings.font.is_empty() {
                theme.font_family.clone()
            } else {
                settings.font.clone().into()
            },
            mono_family: theme.mono_font_family.clone(),
            font_size: settings.font_size as f32,
            line_height: settings.line_height as f32,
            paragraph_spacing: settings.paragraph_spacing as f32,
            column_width: settings.column_width as f32,
            indent: settings.indent,
            publisher: settings.publisher_styles,
        }
    }

    pub fn line(&self) -> f32 {
        (self.font_size * self.line_height).round()
    }
}

/// Colours of the page, taken from the theme once per render.
#[derive(Debug, Clone, Copy, Default)]
pub struct PageColors {
    pub background: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub link: Hsla,
    pub border: Hsla,
}

impl PageColors {
    /// The colours of a page theme (`ViewerSettings::page_theme`); `theme` follows the interface.
    pub fn new(page_theme: &str, cx: &App) -> PageColors {
        let fixed = |background: u32, text: u32, muted: u32, link: u32, border: u32| PageColors {
            background: rgb(background).into(),
            text: rgb(text).into(),
            muted: rgb(muted).into(),
            link: rgb(link).into(),
            border: rgb(border).into(),
        };
        match page_theme {
            // Text contrast: paper 14:1, sepia 8:1, night 11:1.
            "paper" => fixed(0xfbf8f1, 0x23211e, 0x6e6a63, 0x2a5aa8, 0xe4ddd0),
            "sepia" => fixed(0xf4ecd8, 0x4a3a2c, 0x7d6a55, 0x8a4516, 0xdfd1b4),
            "night" => fixed(0x101010, 0xc9c6c0, 0x86827c, 0x7fa8de, 0x2a2a2a),
            _ => {
                let theme = cx.theme();
                PageColors {
                    background: theme.background,
                    text: theme.foreground,
                    muted: theme.muted_foreground,
                    link: theme.link,
                    border: theme.border,
                }
            }
        }
    }
}
