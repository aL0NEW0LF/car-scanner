//! What is built into the app besides its code: the icons. The fonts are in `theme.rs`.

use std::borrow::Cow;

use gpui_kit::assets::{Assets, icon_assets};
use gpui_kit::{AssetSource, Result, SharedString};

// Beyond those that the components of the kit bring. `IconName` has many more: one that is used
// without being listed here stays invisible.
icon_assets!(
    AppIcons,
    [
        ArrowLeft,
        Engine,
        Gauge,
        Plug,
        Route,
        Settings,
        SquareTerminal,
        Trash
    ]
);

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match AppIcons.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(AppIcons.list(path)?);
        Ok(paths)
    }
}
