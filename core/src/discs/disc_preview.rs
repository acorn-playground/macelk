//! A disc image's catalogue as a web page, for Quick Look: its title, boot option and files (each side of a double-sided DFS
//! disc, and every ADFS directory), with addresses as *INFO shows them.

use super::adfs_disc::ADFSDisc;
use super::disc::{Disc, ImageFormat};
use super::disc_volume::{DiscVolume, Item, Location, ReadError};
use crate::portability::text::{byte_count, finder_order};

pub fn html(image: &[u8], file_name: &str) -> String {
    page(file_name, &body(image, file_name).unwrap_or_else(|problem| note(&problem, image.len())))
}

fn body(image: &[u8], file_name: &str) -> Result<String, String> {
    let format = ImageFormat::from_path(file_name).ok_or_else(|| ReadError::Unrecognised.to_string())?;
    if matches!(format, ImageFormat::Img | ImageFormat::Dos) {
        return Ok(note("A DOS disc, for the Master 512.", image.len()));
    }
    let disc = Disc::from_image(image, format).map_err(|_| "This disc image can’t be read.".to_string())?;
    let volume = DiscVolume::new(&disc).map_err(|error| error.to_string())?;
    Ok(sections(&volume))
}

fn sections(volume: &DiscVolume) -> String {
    if let DiscVolume::Dfs(sides) = volume {
        let section = |(side, catalogue): (usize, &super::dfs_disc::DFSDisc)| {
            Section {
                heading: (sides.len() == 2).then(|| format!("Side {}", if side == 0 { "0" } else { "2" })),
                title: Some(volume.title(side)),
                boot: Some(volume.boot_option(side)),
                free: Some(volume.free_sectors(side)),
                items: volume.items(Location { side, ..Location::default() }).unwrap_or_default(),
                adfs: false,
                formatted: catalogue.sector_count() > 2,
            }
            .html()
        };
        return sides.iter().enumerate().map(section).collect();
    }
    let mut html = Section {
        heading: None,
        title: Some(volume.title(0)),
        boot: Some(volume.boot_option(0)),
        free: Some(volume.free_sectors(0)),
        items: items(volume, ADFSDisc::ROOT_SECTOR),
        adfs: true,
        formatted: true,
    }
    .html();
    add_directories(&mut html, volume, ADFSDisc::ROOT_SECTOR, "$", 0);
    html
}

/// Then each directory, depth first, as $.Games.Arcade.
fn add_directories(html: &mut String, volume: &DiscVolume, sector: usize, path: &str, depth: usize) {
    if depth >= 16 {
        return;
    }
    for item in items(volume, sector).iter().filter(|item| item.is_directory) {
        let name = format!("{path}.{}", item.name);
        *html += &Section {
            heading: Some(name.clone()),
            title: None,
            boot: None,
            free: None,
            items: items(volume, item.start_sector),
            adfs: true,
            formatted: true,
        }
        .html();
        add_directories(html, volume, item.start_sector, &name, depth + 1);
    }
}

fn items(volume: &DiscVolume, directory: usize) -> Vec<Item> {
    let mut items = volume.items(Location { directory, ..Location::default() }).unwrap_or_default();
    items.sort_by(|a, b| finder_order(&a.name, &b.name));
    items
}

struct Section {
    heading: Option<String>,
    title: Option<String>,
    boot: Option<i64>,
    free: Option<usize>,
    items: Vec<Item>,
    adfs: bool,
    formatted: bool,
}

impl Section {
    fn html(&self) -> String {
        let mut html = "<section>".to_string();
        if let Some(heading) = &self.heading {
            html += &format!("<h2>{}</h2>", escape(heading));
        }
        match self.title.as_deref() {
            Some("") => html += "<h1><span class=dim>No title</span></h1>",
            Some(title) => html += &format!("<h1>{}</h1>", escape(title)),
            None => {}
        }
        if !self.formatted {
            return html + "<p class=dim>Not formatted.</p></section>";
        }
        let mut facts = Vec::new();
        if let Some(boot) = self.boot {
            facts.push(format!("Boot: {}", ["None", "*LOAD", "*RUN", "*EXEC"][boot as usize & 3]));
        }
        facts.push(match self.items.len() {
            1 => "1 file".to_string(),
            count => format!("{count} files"),
        });
        if let Some(free) = self.free {
            facts.push(byte_count(free as u64 * 256) + " free");
        }
        html += &format!("<p class=facts>{}</p>", facts.join(" · "));
        if self.items.is_empty() {
            return html + "</section>";
        }
        html += "<table><tr><th>Name</th><th>Load</th><th>Exec</th><th>Length</th><th>Access</th></tr>";
        for item in &self.items {
            html += &format!("<tr><td>{}{}</td>", if item.is_directory { "📁 " } else { "" }, escape(&item.name));
            if item.is_directory {
                html += "<td></td><td></td><td></td>";
            } else {
                let (load, exec) = (hex(item.load_address, self.adfs), hex(item.execution_address, self.adfs));
                html += &format!("<td>{load}</td><td>{exec}</td><td>{:06X}</td>", item.length);
            }
            html += &format!("<td>{}</td></tr>", escape(&item.access));
        }
        html + "</table></section>"
    }
}

fn note(text: &str, size: usize) -> String {
    format!("<section><p>{}</p><p class=dim>{}</p></section>", escape(text), byte_count(size as u64))
}

/// As *INFO shows them: DFS's six digits (FF for the I/O processor), ADFS's eight.
fn hex(address: u32, adfs: bool) -> String {
    if adfs {
        format!("{address:08X}")
    } else if address >= 0xFFFF_0000 {
        format!("FF{:04X}", address & 0xFFFF)
    } else {
        format!("{address:06X}")
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn page(title: &str, body: &str) -> String {
    format!(
        r##"<!doctype html>
<html><head><meta charset="utf-8"><title>{}</title>
<style>
:root {{ color-scheme: light dark; --dim: #6e6e73; --rule: #d2d2d7; --stripe: #f5f5f7; }}
@media (prefers-color-scheme: dark) {{ :root {{ --dim: #98989d; --rule: #3a3a3c; --stripe: #1c1c1e; }} }}
body {{ font: 13px -apple-system, sans-serif; margin: 20px 24px; }}
h1 {{ font-size: 20px; margin: 0 0 2px; }}
h2 {{ font-size: 13px; margin: 24px 0 4px; color: var(--dim); font-weight: 600; }}
.facts, .dim {{ color: var(--dim); margin: 0 0 10px; }}
table {{ border-collapse: collapse; width: 100%; }}
th {{ text-align: left; font-weight: 600; color: var(--dim); border-bottom: 1px solid var(--rule); padding: 4px 8px; }}
td {{ padding: 3px 8px; font: 12px ui-monospace, Menlo, monospace; }}
td:first-child {{ font: 13px -apple-system, sans-serif; }}
tr:nth-child(even) td {{ background: var(--stripe); }}
</style></head><body>{body}</body></html>"##,
        escape(title)
    )
}
