// Référence du port : compilée (cargo check) contre gpui-kit 1.0, pas encore regardée à l'écran.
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
