//! Icons and images embedded in the binary: the Lucide icons Reliure adds to gpui-kit's
//! defaults (not the whole 1,800-icon catalog), and the logo.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

gpui_kit::assets::icon_assets!(
    pub ReliureIcons,
    [
        LayoutDashboard,
        LibraryBig,
        Zap,
        Rows3,
        Compass,
        StickyNote,
        LayoutGrid,
        List,
        Tablet,
        X,
        Trash,
        RefreshCw,
        ArrowLeftRight,
        Download,
        Settings,
        Pencil,
        Bookmark,
        BookmarkCheck,
        Highlighter
    ]
);

/// Path of the logo for `img(…)`.
pub const LOGO: &str = "img/reliure-logo.png";
static LOGO_BYTES: &[u8] = include_bytes!("../assets/img/reliure-logo.png");

/// Asset source given to GPUI: our own files and icons first, then gpui-kit's defaults.
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == LOGO {
            return Ok(Some(Cow::Borrowed(LOGO_BYTES)));
        }
        if let Some(bytes) = ReliureIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(ReliureIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}
