use std::{fs, io, path::Path};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Sidebar,
    Profile,
    Inspector,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub sidebar: bool,
    pub profile: bool,
    pub inspector: bool,
    pub reverse_scroll: bool,
    pub collections: bool,
    pub items: bool,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            sidebar: true,
            profile: true,
            inspector: true,
            reverse_scroll: false,
            collections: true,
            items: true,
        }
    }
}
impl Layout {
    pub fn toggle(&mut self, p: Panel) {
        let visible = match p {
            Panel::Sidebar => &mut self.sidebar,
            Panel::Profile => &mut self.profile,
            Panel::Inspector => &mut self.inspector,
        };
        *visible = !*visible;
    }
    pub fn load(path: &Path) -> Self {
        let Ok(bytes) = fs::read(path) else {
            return Self::default();
        };
        match bytes.as_slice() {
            [1, a, b, c, d, e, f] if bytes.iter().all(|n| *n <= 1) => Self {
                sidebar: *a == 1,
                profile: *b == 1,
                inspector: *c == 1,
                reverse_scroll: *d == 1,
                collections: *e == 1,
                items: *f == 1,
            },
            _ => Self::default(),
        }
    }
    pub fn save(self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?
        }
        fs::write(
            path,
            [
                1,
                self.sidebar as u8,
                self.profile as u8,
                self.inspector as u8,
                self.reverse_scroll as u8,
                self.collections as u8,
                self.items as u8,
            ],
        )
    }
}
