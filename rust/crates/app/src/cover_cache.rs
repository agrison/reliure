//! Least-recently-used cache of decoded covers.
use gpui_kit::*;
use std::collections::HashMap;
use std::sync::Arc;

pub struct CoverCache {
    capacity: usize,
    tick: u64,
    items: HashMap<Resource, Slot>,
}
struct Slot {
    item: ImageCacheItem,
    last_used: u64,
}

impl CoverCache {
    pub fn new(capacity: usize, cx: &mut App) -> Entity<CoverCache> {
        let cache = cx.new(|_| CoverCache {
            capacity,
            tick: 0,
            items: HashMap::new(),
        });
        cx.observe_release(&cache, |cache, cx| {
            for (_, slot) in cache.items.drain() {
                if let Some(Ok(image)) = slot.item.get() {
                    cx.drop_image(image, None);
                }
            }
        })
        .detach();
        cache
    }
    /// Forgets one cover, for when its file was replaced (fiches 11 and 22).
    #[allow(dead_code)] // used from fiche 11
    pub fn remove(&mut self, path: &std::path::Path, cx: &mut App) {
        let key = Resource::Path(path.into());
        if let Some(slot) = self.items.remove(&key)
            && let Some(Ok(image)) = slot.item.get()
        {
            cx.drop_image(image, None);
        }
    }

    fn evict_oldest(&mut self, window: &mut Window, cx: &mut App) {
        let oldest = self
            .items
            .iter()
            .min_by_key(|(_, slot)| slot.last_used)
            .map(|(key, _)| key.clone());
        if let Some(slot) = oldest.and_then(|key| self.items.remove(&key))
            && let Some(Ok(image)) = slot.item.get()
        {
            cx.drop_image(image, Some(window));
        }
    }
}
impl ImageCache for CoverCache {
    fn load(
        &mut self,
        resource: &Resource,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        self.tick += 1;
        if !self.items.contains_key(resource) {
            if self.items.len() >= self.capacity {
                self.evict_oldest(window, cx);
            }
            self.items.insert(
                resource.clone(),
                Slot {
                    item: ImageCacheItem::new(resource, cx),
                    last_used: 0,
                },
            );
        }
        let slot = self.items.get_mut(resource)?;
        slot.last_used = self.tick;
        slot.item.use_image(window)
    }
}

/// The cover file, or the initials on a gradient when there is none or it cannot be read.
pub fn cover_element(
    covers: &Entity<CoverCache>,
    cover: Option<&std::path::PathBuf>,
    tint: (Hsla, Hsla),
    initials: SharedString,
    large: bool,
) -> AnyElement {
    use gpui_kit::prelude::FluentBuilder as _;
    let (from, to) = tint;
    let placeholder = move || {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(linear_gradient(
                145.,
                linear_color_stop(from, 0.),
                linear_color_stop(to, 1.),
            ))
            .text_color(hsla(0., 0., 1., 0.85))
            .font_weight(FontWeight::BOLD)
            .when(large, |d| d.text_2xl())
            .when(!large, |d| d.text_xs())
            .child(initials.clone())
            .into_any_element()
    };
    match cover {
        Some(path) => img(path.clone())
            .image_cache(covers)
            .size_full()
            .object_fit(ObjectFit::Cover)
            .with_fallback(placeholder)
            .into_any_element(),
        None => placeholder(),
    }
}
