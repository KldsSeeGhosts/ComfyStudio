use crate::state::{GalleryFilter, StudioApp};
use comfy_core::types::GenerationResult;
use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    rc::Rc,
};

#[derive(Default)]
pub struct TakeIndex {
    ids: HashMap<String, usize>,
    projects: HashMap<String, Vec<usize>>,
    favorites: HashMap<String, Vec<usize>>,
    children: HashMap<String, Vec<usize>>,
    gallery: RefCell<Option<(GalleryFilter, String, Rc<[usize]>)>>,
    /// Cached visible indices for the Studio hosts (brief H2), keyed by the feed
    /// favorites flag. The index itself is rebuilt on `invalidate_takes`, so this
    /// cache never outlives a take or favorite change.
    shown: RefCell<Option<(bool, Rc<[usize]>)>>,
}

impl StudioApp {
    pub fn invalidate_takes(&mut self) {
        self.take_index.take();
        self.takes_revision += 1;
    }
    fn index(&self) -> &TakeIndex {
        self.take_index.get_or_init(|| {
            let mut idx = TakeIndex::default();
            for (i, r) in self.results.iter().enumerate() {
                idx.ids.insert(r.id.clone(), i);
                let project = r.project.as_deref().unwrap_or("default");
                idx.projects.entry(project.into()).or_default().push(i);
                if self.favorites.contains(&r.id) {
                    idx.favorites.entry(project.into()).or_default().push(i);
                }
                if let Some(p) = &r.parent {
                    idx.children.entry(p.clone()).or_default().push(i);
                }
            }
            idx
        })
    }
    pub fn take(&self, id: &str) -> Option<&GenerationResult> {
        Some(self.results[*self.index().ids.get(id)?].as_ref())
    }
    /// The position of a take in `results`, for index-based lookups (brief H3) that
    /// must not scan the take list per id.
    pub fn result_index(&self, id: &str) -> Option<usize> {
        self.index().ids.get(id).copied()
    }
    /// Visible indices for the current host (brief H2): Gallery delegates to
    /// `gallery_indices`; the Studio feed uses the project index, favorites included
    /// when the feed shows only favorites. Cached until the take index rebuilds.
    pub fn shown_indices(&self) -> Rc<[usize]> {
        if self.page == crate::state::Page::Gallery {
            let filter = if self.gallery_favorites_only
                && self.gallery_filter == GalleryFilter::All
            {
                GalleryFilter::Favorites
            } else {
                self.gallery_filter
            };
            return self.gallery_indices(filter);
        }
        let favorites_only = self.feed_favorites;
        {
            let cache = self.index().shown.borrow();
            if let Some((fav, indices)) = cache.as_ref()
                && *fav == favorites_only
            {
                return indices.clone();
            }
        }
        let indices: Rc<[usize]> = self
            .project_indices(&self.active_project, favorites_only)
            .iter()
            .copied()
            .collect();
        *self.index().shown.borrow_mut() = Some((favorites_only, indices.clone()));
        indices
    }
    pub fn project_indices(&self, id: &str, favorites: bool) -> &[usize] {
        let idx = self.index();
        (if favorites {
            &idx.favorites
        } else {
            &idx.projects
        })
        .get(id)
        .map(Vec::as_slice)
        .unwrap_or_default()
    }
    pub fn children_of(&self, id: &str) -> impl Iterator<Item = &GenerationResult> {
        self.index()
            .children
            .get(id)
            .into_iter()
            .flatten()
            .map(|i| self.results[*i].as_ref())
            .filter(|r| r.project.as_deref().unwrap_or("default") == self.active_project)
    }
    pub fn gallery_indices(&self, filter: GalleryFilter) -> Rc<[usize]> {
        let mut cache = self.index().gallery.borrow_mut();
        let query = self.gallery_search.text.trim();
        if let Some((f, q, indices)) = cache.as_ref()
            && *f == filter
            && q == query
        {
            return indices.clone();
        }
        let needle = query.as_bytes();
        let contains_icase = |haystack: &str| {
            let h = haystack.as_bytes();
            !needle.is_empty()
                && h.len() >= needle.len()
                && h.windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle))
        };
        let indices: Rc<[usize]> = self
            .results
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                let keep = match filter {
                    GalleryFilter::All => true,
                    GalleryFilter::Favorites => self.favorites.contains(&r.id),
                    GalleryFilter::Saved => r.asset.kind != "temp",
                    GalleryFilter::Temp => r.asset.kind == "temp",
                };
                keep && (needle.is_empty()
                    || contains_icase(&r.title)
                    || contains_icase(&r.workflow)
                    || contains_icase(&r.asset.filename))
            })
            .map(|(i, _)| i)
            .collect();
        *cache = Some((filter, query.into(), indices.clone()));
        indices
    }
}
pub type LazyIndex = OnceCell<TakeIndex>;
