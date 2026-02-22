use crate::core::resolver::ResolvedContent;

#[derive(Debug, Clone)]
pub struct IndexedLink {
    pub index: usize,
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub url: String,
    pub markdown: String,
    pub links: Vec<IndexedLink>,
    pub source: String,
}

#[derive(Debug, Default)]
pub struct NavHistory {
    stack: Vec<HistoryEntry>,
}

impl NavHistory {
    pub fn new() -> Self {
        Self { stack: Vec::new() }
    }

    pub fn push(&mut self, entry: HistoryEntry) {
        self.stack.push(entry);
    }

    pub fn current(&self) -> Option<&HistoryEntry> {
        self.stack.last()
    }

    pub fn back(&mut self) -> Option<&HistoryEntry> {
        if self.stack.len() > 1 {
            self.stack.pop();
            self.stack.last()
        } else {
            self.stack.last()
        }
    }

    pub fn replace_current(&mut self, entry: HistoryEntry) {
        if self.stack.is_empty() {
            self.stack.push(entry);
        } else {
            let last = self.stack.last_mut().unwrap();
            *last = entry;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.stack.is_empty()
    }
}

impl From<ResolvedContent> for HistoryEntry {
    fn from(rc: ResolvedContent) -> Self {
        Self {
            url: rc.url,
            markdown: rc.markdown,
            links: Vec::new(),
            source: rc.source.label().to_string(),
        }
    }
}
