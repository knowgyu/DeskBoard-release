//! FR-73: PowerPoint "Slides Package" clipboard bytes. Bytes in, bytes out.
//!
//! A plain Ctrl+V in PowerPoint uses the destination theme: theme colors, theme fonts and the
//! slide's own background follow the target deck (measured 2026-12-21, Office 16.0.20625).
//! `bake` writes those as fixed values so the same plain paste keeps the look. Everything else
//! in the package is copied unchanged.
use regex::{Captures, Regex};
use std::{
    collections::HashMap,
    io::{Cursor, Read, Write},
    sync::LazyLock,
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

type Zip<'a> = ZipArchive<Cursor<&'a [u8]>>;
const PART_LIMIT: u64 = 64 << 20;
const NAMES: [&str; 12] = [
    "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];
static RE: LazyLock<[Regex; 10]> = LazyLock::new(|| {
    [
        r#"([\w:]+)="([^"]*)""#,
        r"<Relationship\s[^>]*>",
        r#"(?s)<a:schemeClr val="(\w+)">(.*?)</a:schemeClr>"#,
        r#"<a:schemeClr val="(\w+)"\s*/>"#,
        r#"typeface="\+(m[jn]-(?:lt|ea|cs))""#,
        r"(?s)<p:bg>(.*?)</p:bg>",
        r#"<p:cNvPr id="(\d+)""#,
        r"<a:overrideClrMapping\s[^>]*>",
        r"<p:clrMap\s[^>]*>",
        r"<(/?)([\w:]+)[^>]*?(/?)>",
    ]
    .map(|r| Regex::new(r).unwrap())
});
const ATTR: usize = 0;
const REL: usize = 1;
const PAIRED: usize = 2;
const SINGLE: usize = 3;
const FONT: usize = 4;
const BG: usize = 5;
const ID: usize = 6;
const OVERRIDE: usize = 7;
const CLRMAP: usize = 8;
const TAG: usize = 9;

fn attrs(tag: &str) -> HashMap<String, String> {
    RE[ATTR]
        .captures_iter(tag)
        .map(|c| (c[1].to_owned(), c[2].to_owned()))
        .collect()
}
fn attr(tag: &str, name: &str) -> Option<String> {
    attrs(tag).remove(name)
}
fn text(z: &mut Zip, name: &str) -> Option<String> {
    let mut f = z.by_name(name).ok()?;
    if f.size() > PART_LIMIT {
        return None;
    }
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    Some(s)
}
fn resolve(part: &str, target: &str) -> String {
    if let Some(t) = target.strip_prefix('/') {
        return t.into();
    }
    let mut segs: Vec<&str> = part.split('/').collect();
    segs.pop();
    for s in target.split('/') {
        match s {
            ".." => {
                segs.pop();
            }
            "." | "" => {}
            s => segs.push(s),
        }
    }
    segs.join("/")
}
/// Targets of the relationships of `part` whose type is `kind` ("" = package root).
fn related(z: &mut Zip, part: &str, kind: &str) -> Vec<String> {
    let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
    let rels = if dir.is_empty() {
        format!("_rels/{file}.rels")
    } else {
        format!("{dir}/_rels/{file}.rels")
    };
    let Some(xml) = text(z, &rels) else {
        return vec![];
    };
    RE[REL]
        .find_iter(&xml)
        .filter_map(|m| {
            let a = attrs(m.as_str());
            let fits = a.get("Type")?.rsplit('/').next() == Some(kind)
                && a.get("TargetMode").map(String::as_str) != Some("External");
            fits.then(|| resolve(part, &a["Target"]))
        })
        .collect()
}
fn first(z: &mut Zip, part: &str, kind: &str) -> Option<String> {
    related(z, part, kind)
        .into_iter()
        .find(|p| z.index_for_name(p).is_some())
}
fn slides(z: &mut Zip) -> Option<(String, Vec<String>)> {
    let main = first(z, "", "officeDocument")?;
    let slides: Vec<_> = related(z, &main, "slide")
        .into_iter()
        .filter(|p| z.index_for_name(p).is_some())
        .collect();
    Some((main, slides))
}
/// Number of slides in a clipboard package, 0 if it is not one.
pub fn count(bytes: &[u8]) -> usize {
    ZipArchive::new(Cursor::new(bytes))
        .ok()
        .and_then(|mut z| slides(&mut z))
        .map_or(0, |(_, s)| s.len())
}
/// Visible text of the slides (shapes, tables, SmartArt, charts), one paragraph per piece, for search.
pub fn words(bytes: &[u8]) -> String {
    static PARA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<a:p(?:\s[^>]*)?>(.*?)</a:p>").unwrap());
    static RUN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<a:t(?:\s[^>]*)?>(.*?)</a:t>").unwrap());
    let Ok(mut z) = ZipArchive::new(Cursor::new(bytes)) else {
        return String::new();
    };
    let mut out: Vec<String> = vec![];
    for slide in slides(&mut z).map(|(_, s)| s).unwrap_or_default() {
        let mut parts = vec![slide.clone()];
        for kind in ["diagramData", "chart"] {
            parts.extend(related(&mut z, &slide, kind));
        }
        for xml in parts.iter().filter_map(|p| text(&mut z, p)) {
            for p in PARA.captures_iter(&xml) {
                let line: String = RUN.captures_iter(&p[1]).map(|c| unescape(&c[1])).collect();
                let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
                if !line.is_empty() {
                    out.push(line);
                }
            }
        }
    }
    out.join(" · ")
}
fn unescape(s: &str) -> String {
    static ENTITY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&(#x?[0-9A-Fa-f]+|\w+);").unwrap());
    ENTITY
        .replace_all(s, |c: &Captures| {
            let code = match &c[1] {
                "amp" => return "&".into(),
                "lt" => return "<".into(),
                "gt" => return ">".into(),
                "quot" => return "\"".into(),
                "apos" => return "'".into(),
                e => match e.strip_prefix("#x") {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => e.strip_prefix('#').and_then(|d| d.parse().ok()),
                },
            };
            code.and_then(char::from_u32).map_or_else(|| c[0].to_owned(), String::from)
        })
        .into_owned()
}
fn between<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let a = s.find(open)? + open.len();
    let b = a + s[a..].find(close)?;
    Some(&s[a..b])
}
/// Top-level elements of an XML fragment.
fn children(s: &str) -> Vec<&str> {
    let (mut out, mut depth, mut start) = (vec![], 0usize, 0);
    for c in RE[TAG].captures_iter(s) {
        let m = c.get(0).unwrap();
        if &c[1] == "/" {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                out.push(&s[start..m.end()]);
            }
        } else if &c[3] == "/" {
            if depth == 0 {
                out.push(m.as_str());
            }
        } else {
            if depth == 0 {
                start = m.start();
            }
            depth += 1;
        }
    }
    out
}

/// Text defaults a run falls back to when it names no fill or face of its own.
#[derive(Default)]
struct Look {
    fill: Option<String>,
    latin: Option<String>,
    ea: Option<String>,
}
struct Theme {
    colors: HashMap<String, String>,
    map: HashMap<String, String>,
    fonts: HashMap<String, String>,
    backgrounds: Vec<String>,
    /// List styles of title placeholders, other placeholders and free text.
    styles: [Option<String>; 3],
    /// Fix the text/background slots (tx1, tx2, bg1, bg2) too. Only when the slide keeps its own
    /// background: otherwise default text must stay readable on the destination's background.
    slots: bool,
}
impl Theme {
    fn read(z: &mut Zip, slide: &str, xml: &str, pres: &str) -> Option<Self> {
        let layout = first(z, slide, "slideLayout")?;
        let master = first(z, &layout, "slideMaster")?;
        let part = first(z, &master, "theme")?;
        let master_xml = text(z, &master)?;
        let theme = text(z, &part)?;
        let map = RE[OVERRIDE]
            .find(xml)
            .or_else(|| RE[CLRMAP].find(&master_xml))?;
        let scheme = between(&theme, "<a:clrScheme", "</a:clrScheme>")?;
        let colors = NAMES
            .iter()
            .filter_map(|n| {
                let c = children(between(scheme, &format!("<a:{n}>"), &format!("</a:{n}>"))?);
                let tag = *c.first()?;
                let hex = if tag.starts_with("<a:srgbClr") {
                    attr(tag, "val")
                } else if tag.starts_with("<a:sysClr") {
                    attr(tag, "lastClr")
                } else {
                    None
                };
                Some((n.to_string(), hex.filter(|h| h.len() == 6)?))
            })
            .collect();
        let mut fonts = HashMap::new();
        for (key, tag) in [("mj", "majorFont"), ("mn", "minorFont")] {
            let Some(f) = between(&theme, &format!("<a:{tag}>"), &format!("</a:{tag}>")) else {
                continue;
            };
            let face = |open: &str| {
                between(f, open, ">")
                    .and_then(|t| attr(t, "typeface"))
                    .filter(|s| !s.is_empty())
            };
            // An empty East Asian face means "by script"; this app's users write Korean.
            let ea = face("<a:ea ").or_else(|| face("<a:font script=\"Hang\""));
            for (k, v) in [
                ("lt", face("<a:latin ")),
                ("ea", ea),
                ("cs", face("<a:cs ")),
            ] {
                if let Some(v) = v {
                    fonts.insert(format!("{key}-{k}"), v);
                }
            }
        }
        let backgrounds = between(&theme, "<a:bgFillStyleLst>", "</a:bgFillStyleLst>")
            .map(|s| children(s).into_iter().map(String::from).collect())
            .unwrap_or_default();
        let styles = [
            between(&master_xml, "<p:titleStyle>", "</p:titleStyle>"),
            between(&master_xml, "<p:bodyStyle>", "</p:bodyStyle>"),
            between(pres, "<p:defaultTextStyle>", "</p:defaultTextStyle>")
                .or_else(|| between(&master_xml, "<p:otherStyle>", "</p:otherStyle>")),
        ]
        .map(|s| s.map(String::from));
        let mut t = Self {
            colors,
            map: attrs(map.as_str()),
            fonts,
            backgrounds,
            styles,
            slots: true,
        };
        t.slots = t.background(&t.colors(xml)).is_some();
        Some(t)
    }
    fn face(&self, el: Option<&&str>) -> Option<String> {
        let v = attr(el?, "typeface").filter(|v| !v.is_empty())?;
        match v.strip_prefix('+') {
            Some(token) => self.fonts.get(token).cloned(),
            None => Some(v),
        }
    }
    /// Level-1 run defaults of a list style (`<a:lvl1pPr><a:defRPr>`).
    fn look(&self, styles: Option<&str>) -> Look {
        let Some(lvl) = styles.and_then(|s| between(s, "<a:lvl1pPr", "</a:lvl1pPr>")) else {
            return Look::default();
        };
        let Some(def) = lvl.find('>').and_then(|i| {
            children(&lvl[i + 1..])
                .into_iter()
                .find(|k| name(k) == "a:defRPr")
        }) else {
            return Look::default();
        };
        let kids = children(inner(def));
        Look {
            fill: kids
                .iter()
                .find(|k| FILLS.contains(&name(k)))
                .map(|f| self.colors(f)),
            latin: self.face(kids.iter().find(|k| name(k) == "a:latin")),
            ea: self.face(kids.iter().find(|k| name(k) == "a:ea")),
        }
    }
    /// Theme fonts of a `fontRef` index ("major" / "minor").
    fn font_ref(&self, idx: &str, look: &mut Look) {
        let key = if idx == "major" { "mj" } else { "mn" };
        look.latin = self
            .fonts
            .get(&format!("{key}-lt"))
            .cloned()
            .or(look.latin.take());
        look.ea = self
            .fonts
            .get(&format!("{key}-ea"))
            .cloned()
            .or(look.ea.take());
    }
    /// Text in shapes gets the source deck's default face and color where it has none. Shapes
    /// with their own list style are left alone: the run defaults may come from there.
    fn shapes(&self, slide: &str) -> String {
        RE_SP
            .replace_all(slide, |c: &Captures| {
                let sp = &c[0];
                let (Some(a), Some(b)) = (sp.find("<p:txBody>"), sp.rfind("</p:txBody>")) else {
                    return sp.to_owned();
                };
                let body = &sp[a..b];
                if !body.contains("<a:lstStyle/>") {
                    return sp.to_owned();
                }
                let kind = match between(sp, "<p:ph", ">") {
                    Some(ph)
                        if matches!(attr(ph, "type").as_deref(), Some("title" | "ctrTitle")) =>
                    {
                        0
                    }
                    Some(_) => 1,
                    None => 2,
                };
                let mut look = self.look(self.styles[kind].as_deref());
                if let Some(f) = between(sp, "<a:fontRef", "</a:fontRef>")
                    .or_else(|| between(sp, "<a:fontRef", "/>"))
                {
                    self.font_ref(&attr(f, "idx").unwrap_or_default(), &mut look);
                    if let Some(color) = f
                        .find('>')
                        .map(|i| &f[i + 1..])
                        .and_then(|k| children(k).first().copied())
                    {
                        look.fill = Some(format!("<a:solidFill>{color}</a:solidFill>"));
                    }
                }
                format!("{}{}{}", &sp[..a], runs(body, &look), &sp[b..])
            })
            .into_owned()
    }
    fn hex(&self, name: &str) -> Option<&str> {
        if !self.slots && matches!(name, "tx1" | "tx2" | "bg1" | "bg2") {
            return None;
        }
        let name = self.map.get(name).map_or(name, String::as_str);
        self.colors.get(name).map(String::as_str)
    }
    /// Theme color references → fixed RGB, keeping tint/shade/alpha children. `phClr` stays.
    fn colors(&self, xml: &str) -> String {
        let s = RE[PAIRED].replace_all(xml, |c: &Captures| match self.hex(&c[1]) {
            Some(h) => format!(r#"<a:srgbClr val="{h}">{}</a:srgbClr>"#, &c[2]),
            None => c[0].to_owned(),
        });
        RE[SINGLE]
            .replace_all(&s, |c: &Captures| match self.hex(&c[1]) {
                Some(h) => format!(r#"<a:srgbClr val="{h}"/>"#),
                None => c[0].to_owned(),
            })
            .into_owned()
    }
    /// "+mj-lt" style theme font references → the source theme's face names.
    fn fonts(&self, xml: &str) -> String {
        RE[FONT]
            .replace_all(xml, |c: &Captures| match self.fonts.get(&c[1]) {
                Some(f) => format!(r#"typeface="{f}""#),
                None => c[0].to_owned(),
            })
            .into_owned()
    }
    /// The slide's own background as a shape fill. Inherited backgrounds return None: they follow
    /// the destination like every other slide there.
    fn background(&self, slide: &str) -> Option<String> {
        let bg = RE[BG].captures(slide)?.get(1)?.as_str();
        let body = &bg[bg.find('>')? + 1..];
        let fill = if bg.starts_with("<p:bgPr") {
            children(body).first()?.to_string()
        } else if bg.starts_with("<p:bgRef") {
            let idx: usize = attr(&bg[..bg.find('>')?], "idx")?.parse().ok()?;
            let style = self.backgrounds.get(idx.checked_sub(1001)?)?;
            let color = *children(body).first()?;
            if !color.starts_with("<a:srgbClr") || style.contains("<a:blip") {
                return None;
            }
            let val = attr(color, "val")?;
            let base = color
                .strip_suffix("</a:srgbClr>")
                .map_or("", |c| &c[c.find('>').unwrap() + 1..]);
            let ph = RE[PAIRED].replace_all(style, |c: &Captures| match &c[1] {
                "phClr" => format!(r#"<a:srgbClr val="{val}">{base}{}</a:srgbClr>"#, &c[2]),
                _ => c[0].to_owned(),
            });
            let ph = RE[SINGLE].replace_all(&ph, |c: &Captures| match &c[1] {
                "phClr" => format!(r#"<a:srgbClr val="{val}">{base}</a:srgbClr>"#),
                _ => c[0].to_owned(),
            });
            self.colors(&ph)
        } else {
            return None;
        };
        ["<a:solidFill", "<a:gradFill", "<a:blipFill", "<a:pattFill"]
            .iter()
            .any(|f| fill.starts_with(f))
            .then_some(fill)
    }
}
/// Puts a locked full-slide rectangle with `fill` behind every other shape.
fn behind(slide: &str, fill: &str, (cx, cy): (&str, &str)) -> Option<String> {
    let tree = slide.find("<p:spTree>")?;
    let rest = &slide[tree..];
    let at = tree
        + [
            ("</p:grpSpPr>", rest.find("</p:grpSpPr>")),
            ("<p:grpSpPr/>", rest.find("<p:grpSpPr/>")),
        ]
        .into_iter()
        .filter_map(|(t, i)| Some(i? + t.len()))
        .min()?;
    let id = RE[ID]
        .captures_iter(slide)
        .filter_map(|c| c[1].parse::<u32>().ok())
        .max()
        .unwrap_or(1)
        + 1;
    let shape = format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="배경"/><p:cNvSpPr><a:spLocks noGrp="1" noRot="1" noMove="1" noResize="1" noTextEdit="1"/></p:cNvSpPr><p:nvPr userDrawn="1"/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{fill}<a:ln><a:noFill/></a:ln></p:spPr></p:sp>"#
    );
    Some(format!("{}{shape}{}", &slide[..at], &slide[at..]))
}
fn name(el: &str) -> &str {
    let s = &el[1..];
    &s[..s.find([' ', '>', '/']).unwrap_or(s.len())]
}
fn inner(el: &str) -> &str {
    match (el.find('>'), el.rfind("</")) {
        (Some(a), Some(b)) if !el[..a].ends_with('/') && a < b => &el[a + 1..b],
        _ => "",
    }
}
fn open(el: &str) -> &str {
    &el[..el.find('>').map_or(el.len(), |i| i + 1)]
}
const FILLS: [&str; 6] = [
    "a:noFill",
    "a:solidFill",
    "a:gradFill",
    "a:blipFill",
    "a:pattFill",
    "a:grpFill",
];
const COLORS: [&str; 6] = [
    "a:srgbClr",
    "a:schemeClr",
    "a:prstClr",
    "a:sysClr",
    "a:scrgbClr",
    "a:hslClr",
];
static RE_SP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<p:sp[ >].*?</p:sp>").unwrap());
static RUN: LazyLock<[Regex; 3]> = LazyLock::new(|| {
    [
        r"<a:(rPr|endParaRPr)(\s[^>]*?)?/>",
        r"(?s)<a:(rPr|endParaRPr)(\s[^>]*)?>(.*?)</a:(?:rPr|endParaRPr)>",
        r"<a:r><a:t>",
    ]
    .map(|r| Regex::new(r).unwrap())
});
fn rank(n: &str) -> u8 {
    match n {
        "a:ln" => 0,
        n if FILLS.contains(&n) => 1,
        "a:effectLst" | "a:effectDag" => 2,
        "a:highlight" => 3,
        "a:uLnTx" | "a:uLn" => 4,
        "a:uFillTx" | "a:uFill" => 5,
        "a:latin" => 6,
        "a:ea" => 7,
        "a:cs" => 8,
        "a:sym" => 9,
        "a:hlinkClick" => 10,
        "a:hlinkMouseOver" => 11,
        "a:rtl" => 12,
        _ => 13,
    }
}
/// Runs (and paragraph ends) get `look` wherever they name no fill, latin or East Asian face.
/// Hyperlinks keep their theme link color.
fn runs(body: &str, look: &Look) -> String {
    let s = RUN[0].replace_all(body, "<a:$1$2></a:$1>");
    let s = RUN[2].replace_all(&s, "<a:r><a:rPr></a:rPr><a:t>");
    RUN[1]
        .replace_all(&s, |c: &Captures| {
            let kids = children(c.get(3).map_or("", |m| m.as_str()));
            let has = |names: &[&str]| kids.iter().any(|k| names.contains(&name(k)));
            let mut add = vec![];
            if let Some(f) = look
                .fill
                .as_ref()
                .filter(|_| !has(&FILLS) && !has(&["a:hlinkClick", "a:hlinkMouseOver"]))
            {
                add.push(f.clone());
            }
            if let Some(f) = look.latin.as_ref().filter(|_| !has(&["a:latin"])) {
                add.push(format!(r#"<a:latin typeface="{f}"/>"#));
            }
            if let Some(f) = look.ea.as_ref().filter(|_| !has(&["a:ea"])) {
                add.push(format!(r#"<a:ea typeface="{f}"/>"#));
            }
            let mut all: Vec<String> = kids.iter().map(|k| k.to_string()).chain(add).collect();
            all.sort_by_key(|k| rank(name(k)));
            format!(
                "<a:{0}{1}>{2}</a:{0}>",
                &c[1],
                c.get(2).map_or("", |m| m.as_str()),
                all.concat()
            )
        })
        .into_owned()
}
impl Theme {
    /// Table style colors written into the cells. A pasted table keeps its style id, which
    /// PowerPoint resolves with the destination theme (a renamed copy of the style is not
    /// imported), but explicit cell formatting wins over the style.
    fn tables(&self, slide: &str, styles: &str) -> String {
        let (mut out, mut rest) = (String::with_capacity(slide.len()), slide);
        while let Some(i) = rest.find("<a:tbl>") {
            let Some(j) = rest[i..].find("</a:tbl>").map(|j| i + j + 8) else {
                break;
            };
            out.push_str(&rest[..i]);
            out.push_str(
                &self
                    .table(&rest[i..j], styles)
                    .unwrap_or_else(|| rest[i..j].to_owned()),
            );
            rest = &rest[j..];
        }
        out + rest
    }
    fn table(&self, tbl: &str, styles: &str) -> Option<String> {
        let parts = children(inner(tbl));
        let pr = *parts.iter().find(|p| name(p) == "a:tblPr")?;
        let id = between(pr, "<a:tableStyleId>", "</a:tableStyleId>")?;
        let style = between(styles, &format!(r#"styleId="{id}""#), "</a:tblStyle>")?;
        let layers: HashMap<&str, &str> = children(&style[style.find('>')? + 1..])
            .into_iter()
            .map(|c| (name(c), c))
            .collect();
        let flag = |n: &str| matches!(attr(open(pr), n).as_deref(), Some("1" | "true"));
        let (fr, lr, fc, lc, br, bc) = (
            flag("firstRow"),
            flag("lastRow"),
            flag("firstCol"),
            flag("lastCol"),
            flag("bandRow"),
            flag("bandCol"),
        );
        let rows: Vec<Vec<&str>> = parts
            .iter()
            .filter(|p| name(p) == "a:tr")
            .map(|r| {
                children(inner(r))
                    .into_iter()
                    .filter(|c| name(c) == "a:tc")
                    .collect()
            })
            .collect();
        let nr = rows.len();
        let nc = rows.iter().map(Vec::len).max()?;
        let mut out = vec![];
        for (r, row) in rows.iter().enumerate() {
            for (c, tc) in row.iter().enumerate() {
                // Lowest precedence first: whole table, banded columns, banded rows, first/last
                // column, first/last row, corner cells. Regions are (top, bottom, left, right).
                let all = (0, nr - 1, 0, nc - 1);
                let mut on = vec![("a:wholeTbl", all)];
                if bc && c >= fc as usize && !(lc && c == nc - 1) {
                    on.push((
                        ["a:band1V", "a:band2V"][(c - fc as usize) % 2],
                        (0, nr - 1, c, c),
                    ));
                }
                if br && r >= fr as usize && !(lr && r == nr - 1) {
                    on.push((
                        ["a:band1H", "a:band2H"][(r - fr as usize) % 2],
                        (r, r, 0, nc - 1),
                    ));
                }
                let (top, bottom, left, right) = (r == 0, r == nr - 1, c == 0, c == nc - 1);
                for (yes, part, region) in [
                    (lc && right, "a:lastCol", (0, nr - 1, c, c)),
                    (fc && left, "a:firstCol", (0, nr - 1, c, c)),
                    (lr && bottom, "a:lastRow", (r, r, 0, nc - 1)),
                    (fr && top, "a:firstRow", (r, r, 0, nc - 1)),
                    (lr && lc && bottom && right, "a:seCell", (r, r, c, c)),
                    (lr && fc && bottom && left, "a:swCell", (r, r, c, c)),
                    (fr && lc && top && right, "a:neCell", (r, r, c, c)),
                    (fr && fc && top && left, "a:nwCell", (r, r, c, c)),
                ] {
                    if yes {
                        on.push((part, region));
                    }
                }
                let mut fill = None;
                let mut text = None;
                let mut face = Look::default();
                let mut edges: [Option<String>; 4] = Default::default();
                for (part, (t, b, l, rt)) in on {
                    let Some(layer) = layers.get(part) else {
                        continue;
                    };
                    for el in children(inner(layer)) {
                        let kids = children(inner(el));
                        if name(el) == "a:tcTxStyle" {
                            let font_el = kids
                                .iter()
                                .find(|k| matches!(name(k), "a:fontRef" | "a:font"));
                            match font_el {
                                Some(f) if name(f) == "a:fontRef" => self
                                    .font_ref(&attr(open(f), "idx").unwrap_or_default(), &mut face),
                                Some(f) => {
                                    let fk = children(inner(f));
                                    face.latin = self
                                        .face(fk.iter().find(|k| name(k) == "a:latin"))
                                        .or(face.latin.take());
                                    face.ea = self
                                        .face(fk.iter().find(|k| name(k) == "a:ea"))
                                        .or(face.ea.take());
                                }
                                None => {}
                            }
                            let font = font_el.and_then(|f| {
                                children(inner(f))
                                    .into_iter()
                                    .find(|k| COLORS.contains(&name(k)))
                            });
                            text = kids
                                .iter()
                                .copied()
                                .find(|k| COLORS.contains(&name(k)))
                                .or(font)
                                .or(text);
                            continue;
                        }
                        for k in kids {
                            if name(k) == "a:fill" {
                                fill = children(inner(k)).first().map(|f| f.to_string()).or(fill);
                            } else if name(k) == "a:tcBdr" {
                                let sides: HashMap<&str, &str> = children(inner(k))
                                    .into_iter()
                                    .map(|s| (name(s), s))
                                    .collect();
                                let pick = [
                                    ("lnL", if c == l { "a:left" } else { "a:insideV" }),
                                    ("lnR", if c == rt { "a:right" } else { "a:insideV" }),
                                    ("lnT", if r == t { "a:top" } else { "a:insideH" }),
                                    ("lnB", if r == b { "a:bottom" } else { "a:insideH" }),
                                ];
                                for (i, (to, from)) in pick.into_iter().enumerate() {
                                    let Some(ln) = sides
                                        .get(from)
                                        .and_then(|s| children(inner(s)).first().copied())
                                    else {
                                        continue;
                                    };
                                    if name(ln) == "a:ln" {
                                        let renamed = format!("<a:{to}{}", &ln[5..]);
                                        edges[i] = Some(
                                            renamed
                                                .strip_suffix("</a:ln>")
                                                .map_or(renamed.clone(), |s| {
                                                    format!("{s}</a:{to}>")
                                                }),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                let cell = children(inner(tc));
                let pr = cell.iter().find(|k| name(k) == "a:tcPr");
                let have: Vec<&str> = pr.map(|p| children(inner(p))).unwrap_or_default();
                let mine = |n: &str| have.iter().find(|k| name(k) == n).map(|k| k.to_string());
                let mut props = String::new();
                for (i, n) in ["a:lnL", "a:lnR", "a:lnT", "a:lnB"].iter().enumerate() {
                    props += &mine(n).or(edges[i].take()).unwrap_or_default();
                }
                for n in ["a:lnTlToBr", "a:lnBlToTr", "a:cell3D"] {
                    props += &mine(n).unwrap_or_default();
                }
                props += &have
                    .iter()
                    .find(|k| FILLS.contains(&name(k)))
                    .map(|k| k.to_string())
                    .or(fill)
                    .unwrap_or_default();
                for n in ["a:headers", "a:extLst"] {
                    props += &mine(n).unwrap_or_default();
                }
                let head = pr.map_or("<a:tcPr".to_owned(), |p| {
                    open(p).trim_end_matches(['/', '>']).to_owned()
                });
                face.fill = text.map(|t| format!("<a:solidFill>{t}</a:solidFill>"));
                let mut body = String::new();
                for k in &cell {
                    match name(k) {
                        "a:tcPr" => {}
                        "a:txBody" => body += &runs(k, &face),
                        _ => body += k,
                    }
                }
                let at = cell
                    .iter()
                    .position(|k| name(k) == "a:extLst")
                    .map_or(body.len(), |i| body.len() - cell[i].len());
                body.insert_str(at, &format!("{head}>{props}</a:tcPr>"));
                out.push(format!("{}{body}</a:tc>", open(tc)));
            }
        }
        let mut cells = out.iter();
        let mut s = String::from(open(tbl));
        for p in &parts {
            if name(p) != "a:tr" {
                s += p;
                continue;
            }
            s += open(p);
            for k in children(inner(p)) {
                s += if name(k) == "a:tc" { cells.next()? } else { k };
            }
            s += "</a:tr>";
        }
        Some(s + "</a:tbl>")
    }
}
/// Slide relationships whose parts carry their own theme colors and fonts.
const GRAPHICS: [&str; 5] = [
    "chart",
    "diagramData",
    "diagramColors",
    "diagramQuickStyle",
    "diagramDrawing",
];
/// A copy whose slides no longer depend on the source theme. None if `bytes` is not a package.
pub fn bake(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut z = ZipArchive::new(Cursor::new(bytes)).ok()?;
    let (main, parts) = slides(&mut z)?;
    let pres = text(&mut z, &main)?;
    let size = attrs(between(&pres, "<p:sldSz ", ">")?);
    let size = (size.get("cx")?.as_str(), size.get("cy")?.as_str());
    let styles = first(&mut z, &main, "tableStyles")
        .and_then(|p| text(&mut z, &p))
        .unwrap_or_default();
    let mut changed = HashMap::new();
    for part in parts {
        let xml = text(&mut z, &part)?;
        let Some(theme) = Theme::read(&mut z, &part, &xml, &pres) else {
            continue;
        };
        let mut out = theme.shapes(&theme.fonts(&theme.colors(&theme.tables(&xml, &styles))));
        if let Some(s) = theme.background(&out).and_then(|f| behind(&out, &f, size)) {
            out = s;
        }
        // Charts and SmartArt keep their colors and fonts in their own parts.
        for kind in GRAPHICS {
            for p in related(&mut z, &part, kind) {
                let mut parts = vec![p.clone()];
                if kind == "chart" {
                    parts.extend(related(&mut z, &p, "chartStyle"));
                    parts.extend(related(&mut z, &p, "chartColorStyle"));
                }
                for p in parts {
                    if changed.contains_key(&p) {
                        continue;
                    }
                    let Some(xml) = text(&mut z, &p) else { continue };
                    let baked = theme.fonts(&theme.colors(&xml));
                    if baked != xml {
                        changed.insert(p, baked);
                    }
                }
            }
        }
        if out != xml {
            changed.insert(part, out);
        }
    }
    if changed.is_empty() {
        return Some(bytes.to_vec());
    }
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let f = z.by_index_raw(i).ok()?;
        match changed.get(f.name()) {
            Some(xml) => {
                w.start_file(f.name(), SimpleFileOptions::default()).ok()?;
                w.write_all(xml.as_bytes()).ok()?;
            }
            None => w.raw_copy_file(f).ok()?,
        }
    }
    Some(w.finish().ok()?.into_inner())
}

#[cfg(test)]
#[allow(non_snake_case)]
pub(crate) mod tests {
    use super::*;
    const THEME: &str = r#"<a:theme><a:themeElements><a:clrScheme name="Office"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="44546A"/></a:dk2><a:lt2><a:srgbClr val="E7E6E6"/></a:lt2><a:accent1><a:srgbClr val="4472C4"/></a:accent1><a:accent2><a:srgbClr val="ED7D31"/></a:accent2><a:accent3><a:srgbClr val="A5A5A5"/></a:accent3><a:accent4><a:srgbClr val="FFC000"/></a:accent4><a:accent5><a:srgbClr val="5B9BD5"/></a:accent5><a:accent6><a:srgbClr val="70AD47"/></a:accent6><a:hlink><a:srgbClr val="0563C1"/></a:hlink><a:folHlink><a:srgbClr val="954F72"/></a:folHlink></a:clrScheme><a:fontScheme name="Office"><a:majorFont><a:latin typeface="Georgia" panose="0"/><a:ea typeface=""/><a:cs typeface=""/><a:font script="Hang" typeface="맑은 고딕"/></a:majorFont><a:minorFont><a:latin typeface="Arial"/><a:ea typeface="바탕"/><a:cs typeface=""/></a:minorFont></a:fontScheme><a:fmtScheme><a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"><a:tint val="95000"/></a:schemeClr></a:solidFill><a:gradFill><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"/></a:gs></a:gsLst></a:gradFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;
    const TABLE_STYLES: &str = r#"<a:tblStyleLst def="{S}"><a:tblStyle styleId="{S}" styleName="s"><a:wholeTbl><a:tcTxStyle><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="dk1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:left><a:ln w="1"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:left><a:insideV><a:ln w="2"><a:solidFill><a:schemeClr val="accent3"/></a:solidFill></a:ln></a:insideV></a:tcBdr><a:fill><a:solidFill><a:schemeClr val="accent1"><a:tint val="20000"/></a:schemeClr></a:solidFill></a:fill></a:tcStyle></a:wholeTbl><a:band1H><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"><a:tint val="40000"/></a:schemeClr></a:solidFill></a:fill></a:tcStyle></a:band1H><a:firstRow><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:firstRow></a:tblStyle></a:tblStyleLst>"#;
    const TABLE: &str = r#"<p:graphicFrame><a:graphic><a:graphicData><a:tbl><a:tblPr firstRow="1" bandRow="1"><a:tableStyleId>{S}</a:tableStyleId></a:tblPr><a:tblGrid><a:gridCol w="1"/><a:gridCol w="1"/></a:tblGrid><a:tr h="1"><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="ko-KR"/><a:t>머리</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="ko-KR"/></a:p></a:txBody><a:tcPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:tcPr></a:tc><a:extLst/></a:tr><a:tr h="1"><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>a</a:t></a:r><a:r><a:rPr><a:ln/><a:latin typeface="X"/></a:rPr><a:t>b</a:t></a:r><a:r><a:rPr><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill></a:rPr><a:t>c</a:t></a:r></a:p></a:txBody><a:tcPr marL="5"/></a:tc><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>d</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#;
    fn rels(items: &[(&str, &str)]) -> String {
        let r: String = items
            .iter()
            .enumerate()
            .map(|(i, (kind, target))| format!(r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}" Target="{target}"/>"#, i + 1))
            .collect();
        format!("<Relationships>{r}</Relationships>")
    }
    /// A clipboard package shaped like PowerPoint's: one master, one layout, `slides`.
    pub(crate) fn package(slides: &[&str]) -> Vec<u8> {
        let mut w = ZipWriter::new(Cursor::new(Vec::new()));
        let mut put = |name: &str, body: &str| {
            w.start_file(name, SimpleFileOptions::default()).unwrap();
            w.write_all(body.as_bytes()).unwrap();
        };
        put(
            "_rels/.rels",
            &rels(&[("officeDocument", "clipboard/presentation.xml")]),
        );
        put(
            "clipboard/presentation.xml",
            r#"<p:presentation><p:sldSz cx="12192000" cy="6858000"/><p:defaultTextStyle><a:lvl1pPr><a:defRPr sz="1800"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/></a:defRPr></a:lvl1pPr></p:defaultTextStyle></p:presentation>"#,
        );
        let mut pres = vec![
            ("slideMaster", "slideMasters/slideMaster1.xml".to_string()),
            ("tableStyles", "tableStyles.xml".to_string()),
        ];
        put("clipboard/tableStyles.xml", TABLE_STYLES);
        for (i, s) in slides.iter().enumerate() {
            let name = format!("slides/slide{}.xml", i + 1);
            put(&format!("clipboard/{name}"), s);
            put(
                &format!("clipboard/slides/_rels/slide{}.xml.rels", i + 1),
                &rels(&[("slideLayout", "../slideLayouts/slideLayout1.xml")]),
            );
            pres.push(("slide", name));
        }
        put(
            "clipboard/_rels/presentation.xml.rels",
            &rels(
                &pres
                    .iter()
                    .map(|(k, t)| (*k, t.as_str()))
                    .collect::<Vec<_>>(),
            ),
        );
        put("clipboard/slideLayouts/slideLayout1.xml", "<p:sldLayout/>");
        put(
            "clipboard/slideLayouts/_rels/slideLayout1.xml.rels",
            &rels(&[("slideMaster", "../slideMasters/slideMaster1.xml")]),
        );
        put(
            "clipboard/slideMasters/slideMaster1.xml",
            r#"<p:sldMaster><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:txStyles><p:titleStyle><a:lvl1pPr algn="l"><a:defRPr><a:solidFill><a:schemeClr val="tx2"/></a:solidFill><a:latin typeface="+mj-lt"/><a:ea typeface="+mj-ea"/></a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:schemeClr val="accent6"/></a:solidFill><a:latin typeface="Verdana"/></a:defRPr></a:lvl1pPr></p:bodyStyle></p:txStyles></p:sldMaster>"#,
        );
        put(
            "clipboard/slideMasters/_rels/slideMaster1.xml.rels",
            &rels(&[("theme", "../theme/theme1.xml")]),
        );
        put("clipboard/theme/theme1.xml", THEME);
        put("clipboard/media/image1.png", "not really a png");
        w.finish().unwrap().into_inner()
    }
    pub(crate) fn slide(bg: &str, body: &str) -> String {
        format!(
            r#"<p:sld><p:cSld>{bg}<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/></p:nvGrpSpPr><p:grpSpPr/>{body}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#
        )
    }
    fn read(bytes: &[u8], name: &str) -> String {
        text(&mut ZipArchive::new(Cursor::new(bytes)).unwrap(), name).unwrap()
    }
    const SHAPE: &str = r#"<p:sp><p:nvSpPr><p:cNvPr id="4" name="a"/></p:nvSpPr><p:spPr><a:solidFill><a:schemeClr val="accent2"><a:lumMod val="75000"/></a:schemeClr></a:solidFill></p:spPr><p:style><a:fontRef idx="minor"><a:schemeClr val="tx1"/></a:fontRef></p:style><p:txBody><a:p><a:r><a:rPr><a:solidFill><a:srgbClr val="123456"/></a:solidFill><a:latin typeface="+mj-lt"/><a:ea typeface="+mj-ea"/><a:cs typeface="+mj-cs"/></a:rPr><a:t>x</a:t></a:r><a:r><a:rPr><a:latin typeface="Courier New"/><a:ea typeface="+mn-ea"/></a:rPr><a:t>y</a:t></a:r></a:p></p:txBody></p:sp>"#;

    #[test]
    fn FR73_counts_slides_only_in_packages() {
        assert_eq!(count(&package(&[&slide("", "")])), 1);
        assert_eq!(count(&package(&[&slide("", ""), &slide("", "")])), 2);
        assert_eq!(count(b"PK not a zip"), 0);
        assert_eq!(count(&[]), 0);
    }
    #[test]
    fn FR73_bake_fixes_theme_colors_and_fonts() {
        let p = package(&[&slide("", SHAPE)]);
        let out = read(&bake(&p).unwrap(), "clipboard/slides/slide1.xml");
        assert!(
            out.contains(r#"<a:srgbClr val="ED7D31"><a:lumMod val="75000"/></a:srgbClr>"#),
            "{out}"
        );
        // Text/background slots follow the destination: the slide has no background of its own.
        assert!(
            out.contains(r#"<a:fontRef idx="minor"><a:schemeClr val="tx1"/></a:fontRef>"#),
            "{out}"
        );
        assert!(out.contains(r#"<a:latin typeface="Georgia"/><a:ea typeface="맑은 고딕"/><a:cs typeface="+mj-cs"/>"#), "{out}");
        assert!(
            out.contains(r#"<a:latin typeface="Courier New"/><a:ea typeface="바탕"/>"#),
            "{out}"
        );
        assert!(
            out.contains(r#"<a:srgbClr val="123456"/>"#)
                && !out.contains(r#"schemeClr val="accent"#)
        );
        assert!(!out.contains("배경"), "no own background, no shape");
        // Unchanged parts are copied as they were.
        assert_eq!(
            read(&bake(&p).unwrap(), "clipboard/media/image1.png"),
            "not really a png"
        );
        assert_eq!(count(&bake(&p).unwrap()), 1);
    }
    #[test]
    fn FR73_own_background_becomes_back_shape() {
        let bg = r#"<p:bg><p:bgPr><a:solidFill><a:schemeClr val="bg2"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>"#;
        let out = read(
            &bake(&package(&[&slide(bg, SHAPE)])).unwrap(),
            "clipboard/slides/slide1.xml",
        );
        let shape = r#"<p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="5" name="배경"/>"#;
        assert!(out.contains(shape), "{out}");
        assert!(out.contains(r#"<a:ext cx="12192000" cy="6858000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="E7E6E6"/></a:solidFill><a:ln><a:noFill/></a:ln>"#), "{out}");
        assert!(out.find("name=\"배경\"").unwrap() < out.find("name=\"a\"").unwrap());
        // With its own background the text slots are fixed as well.
        assert!(
            out.contains(r#"<a:fontRef idx="minor"><a:srgbClr val="000000"/></a:fontRef>"#)
                && !out.contains("schemeClr"),
            "{out}"
        );
        // A background style reference uses the theme's list with the given color.
        let styled = r#"<p:bg><p:bgRef idx="1002"><a:schemeClr val="accent1"/></p:bgRef></p:bg>"#;
        let out = read(
            &bake(&package(&[&slide(styled, "")])).unwrap(),
            "clipboard/slides/slide1.xml",
        );
        assert!(out.contains(r#"<a:solidFill><a:srgbClr val="4472C4"><a:tint val="95000"/></a:srgbClr></a:solidFill><a:ln>"#), "{out}");
        for none in [
            r#"<p:bg><p:bgPr><a:noFill/></p:bgPr></p:bg>"#,
            r#"<p:bg><p:bgRef idx="0"><a:schemeClr val="bg1"/></p:bgRef></p:bg>"#,
        ] {
            let out = read(
                &bake(&package(&[&slide(none, "")])).unwrap(),
                "clipboard/slides/slide1.xml",
            );
            assert!(!out.contains("배경"), "{out}");
        }
    }
    #[test]
    fn FR73_every_slide_is_baked_and_plain_packages_pass_through() {
        let p = package(&[&slide("", SHAPE), &slide("", SHAPE)]);
        let out = bake(&p).unwrap();
        assert!(!read(&out, "clipboard/slides/slide2.xml").contains(r#"schemeClr val="accent"#));
        let plain = package(&[&slide("", "")]);
        assert_eq!(bake(&plain).unwrap(), plain);
        assert!(bake(b"nope").is_none());
    }
    #[test]
    fn FR73_table_style_colors_move_into_cells() {
        let out = read(
            &bake(&package(&[&slide("", TABLE)])).unwrap(),
            "clipboard/slides/slide1.xml",
        );
        let cells: Vec<&str> = out.split("<a:tc>").skip(1).collect();
        let head = r#"<a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:latin typeface="Arial"/><a:ea typeface="바탕"/>"#;
        // Header row: style text color, left edge from `left`, inner edge from `insideV`, header fill.
        assert!(
            cells[0].contains(&format!(r#"<a:rPr lang="ko-KR">{head}</a:rPr>"#)),
            "{}",
            cells[0]
        );
        assert!(cells[0].contains(r#"<a:tcPr><a:lnL w="1"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:lnL><a:lnR w="2"><a:solidFill><a:srgbClr val="A5A5A5"/></a:solidFill></a:lnR><a:solidFill><a:srgbClr val="4472C4"/></a:solidFill></a:tcPr></a:tc>"#), "{}", cells[0]);
        // An explicit cell fill wins; the empty paragraph mark gets the text color too.
        assert!(
            cells[1].contains(&format!(
                r#"<a:endParaRPr lang="ko-KR">{head}</a:endParaRPr>"#
            )),
            "{}",
            cells[1]
        );
        assert!(
            cells[1].contains(r#"<a:lnL w="2">"#)
                && cells[1].contains(
                    r#"<a:srgbClr val="FF0000"/></a:solidFill></a:tcPr></a:tc><a:extLst/></a:tr>"#
                ),
            "{}",
            cells[1]
        );
        // First body row is band 1; runs keep their own color, fill goes after an outline.
        let dark = r#"<a:solidFill><a:srgbClr val="000000"/></a:solidFill>"#;
        assert!(cells[2].contains(&format!(r#"<a:r><a:rPr>{dark}<a:latin typeface="Arial"/><a:ea typeface="바탕"/></a:rPr><a:t>a</a:t>"#)), "{}", cells[2]);
        assert!(
            cells[2].contains(&format!(
                r#"<a:rPr><a:ln/>{dark}<a:latin typeface="X"/><a:ea typeface="바탕"/></a:rPr>"#
            )),
            "{}",
            cells[2]
        );
        assert!(
            cells[2].contains(r#"<a:srgbClr val="00FF00"/>"#)
                && cells[2].contains(r#"<a:tcPr marL="5">"#)
        );
        assert!(
            cells[2].contains(r#"<a:srgbClr val="4472C4"><a:tint val="40000"/></a:srgbClr>"#),
            "{}",
            cells[2]
        );
        assert!(cells[3].contains("<a:tcPr>") && cells[3].ends_with("</a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"), "{}", cells[3]);
        assert_eq!(out.matches("<a:tc>").count(), 4);
        assert!(!out.contains("schemeClr"));
    }
    #[test]
    fn FR73_text_without_own_face_or_color_keeps_source_defaults() {
        let sp = |ph: &str, list: &str, runs: &str| {
            format!(
                r#"<p:sp><p:nvSpPr><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/>{list}<a:p>{runs}</a:p></p:txBody></p:sp>"#
            )
        };
        let body = [
            sp(r#"<p:ph type="title"/>"#, "<a:lstStyle/>", "<a:r><a:t>제목</a:t></a:r>"),
            sp(r#"<p:ph idx="1"/>"#, "<a:lstStyle/>", r#"<a:r><a:rPr lang="ko-KR" b="1"/><a:t>본문</a:t></a:r>"#),
            sp("", "<a:lstStyle/>", r#"<a:r><a:rPr><a:hlinkClick r:id="rId9"/></a:rPr><a:t>링크</a:t></a:r><a:endParaRPr/>"#),
            sp("", r#"<a:lstStyle><a:lvl1pPr><a:defRPr><a:latin typeface="Impact"/></a:defRPr></a:lvl1pPr></a:lstStyle>"#, "<a:r><a:t>목록</a:t></a:r>"),
        ]
        .concat();
        let own = read(&bake(&package(&[&slide(r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></p:bgPr></p:bg>"#, &body)])).unwrap(), "clipboard/slides/slide1.xml");
        assert!(own.contains(r#"<a:r><a:rPr><a:solidFill><a:srgbClr val="44546A"/></a:solidFill><a:latin typeface="Georgia"/><a:ea typeface="맑은 고딕"/></a:rPr><a:t>제목</a:t>"#), "{own}");
        let out = read(
            &bake(&package(&[&slide("", &body)])).unwrap(),
            "clipboard/slides/slide1.xml",
        );
        assert!(out.contains(r#"<a:r><a:rPr><a:solidFill><a:schemeClr val="tx2"/></a:solidFill><a:latin typeface="Georgia"/><a:ea typeface="맑은 고딕"/></a:rPr><a:t>제목</a:t>"#), "{out}");
        assert!(out.contains(r#"<a:rPr lang="ko-KR" b="1"><a:solidFill><a:srgbClr val="70AD47"/></a:solidFill><a:latin typeface="Verdana"/></a:rPr>"#), "{out}");
        assert!(out.contains(r#"<a:rPr><a:latin typeface="Arial"/><a:ea typeface="바탕"/><a:hlinkClick r:id="rId9"/></a:rPr>"#), "{out}");
        assert!(out.contains(r#"<a:endParaRPr><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="Arial"/><a:ea typeface="바탕"/></a:endParaRPr>"#), "{out}");
        assert!(
            out.contains("<a:r><a:t>목록</a:t></a:r>"),
            "own list style is left alone: {out}"
        );
    }
    /// `bytes` with `files` added or replaced.
    fn with(bytes: &[u8], files: &[(&str, String)]) -> Vec<u8> {
        let mut z = ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut w = ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..z.len() {
            let f = z.by_index_raw(i).unwrap();
            if !files.iter().any(|(n, _)| *n == f.name()) {
                w.raw_copy_file(f).unwrap();
            }
        }
        for (name, body) in files {
            w.start_file(*name, SimpleFileOptions::default()).unwrap();
            w.write_all(body.as_bytes()).unwrap();
        }
        w.finish().unwrap().into_inner()
    }
    #[test]
    fn FR73_charts_and_smartart_keep_source_theme_colors_and_fonts() {
        // Found with real PowerPoint (tests/slides-matrix.ps1): chart and SmartArt colors live in
        // their own parts and followed the destination theme.
        let colored = r#"<c:spPr><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></c:spPr><a:latin typeface="+mn-lt"/>"#;
        let p = with(
            &package(&[&slide("", "")]),
            &[
                (
                    "clipboard/slides/_rels/slide1.xml.rels",
                    rels(&[
                        ("slideLayout", "../slideLayouts/slideLayout1.xml"),
                        ("chart", "../charts/chart1.xml"),
                        ("diagramColors", "../diagrams/colors1.xml"),
                        ("diagramDrawing", "../diagrams/drawing1.xml"),
                    ]),
                ),
                ("clipboard/charts/chart1.xml", format!("<c:chartSpace>{colored}</c:chartSpace>")),
                ("clipboard/charts/_rels/chart1.xml.rels", rels(&[("chartColorStyle", "colors1.xml"), ("package", "../embeddings/a.xlsx")])),
                ("clipboard/charts/colors1.xml", r#"<cs:colorStyle><a:schemeClr val="accent2"/><a:schemeClr val="tx1"/></cs:colorStyle>"#.into()),
                ("clipboard/diagrams/colors1.xml", r#"<dgm:colorsDef><a:schemeClr val="accent6"><a:tint val="50000"/></a:schemeClr></dgm:colorsDef>"#.into()),
                ("clipboard/diagrams/drawing1.xml", format!("<dsp:drawing>{colored}</dsp:drawing>")),
                ("clipboard/embeddings/a.xlsx", "PK workbook".into()),
            ],
        );
        let out = bake(&p).unwrap();
        let chart = read(&out, "clipboard/charts/chart1.xml");
        assert!(chart.contains(r#"<a:srgbClr val="4472C4"/>"#) && chart.contains(r#"typeface="Arial""#), "{chart}");
        // Without a background of its own, text slots keep following the destination.
        assert_eq!(
            read(&out, "clipboard/charts/colors1.xml"),
            r#"<cs:colorStyle><a:srgbClr val="ED7D31"/><a:schemeClr val="tx1"/></cs:colorStyle>"#
        );
        assert!(read(&out, "clipboard/diagrams/colors1.xml").contains(r#"<a:srgbClr val="70AD47"><a:tint val="50000"/></a:srgbClr>"#));
        assert!(read(&out, "clipboard/diagrams/drawing1.xml").contains(r#"<a:srgbClr val="4472C4"/>"#));
        assert_eq!(read(&out, "clipboard/embeddings/a.xlsx"), "PK workbook");
    }
    #[test]
    fn children_and_paths() {
        assert_eq!(
            children(r#"<a:x/><a:y v="1"><a:y/></a:y><a:z></a:z>"#),
            [r#"<a:x/>"#, r#"<a:y v="1"><a:y/></a:y>"#, "<a:z></a:z>"]
        );
        assert_eq!(
            resolve("clipboard/slides/slide1.xml", "../slideLayouts/a.xml"),
            "clipboard/slideLayouts/a.xml"
        );
        assert_eq!(
            resolve("", "clipboard/presentation.xml"),
            "clipboard/presentation.xml"
        );
        assert_eq!(resolve("x/y.xml", "/z.xml"), "z.xml");
    }
    #[test]
    fn FR73_words_join_runs_and_decode() {
        let one = r#"<p:sld><a:p><a:pPr/><a:r><a:t>3분기 </a:t></a:r><a:r><a:t>견적 &amp; 일정</a:t></a:r></a:p><a:p><a:endParaRPr/></a:p></p:sld>"#;
        let two = r#"<p:sld><a:tbl><a:p><a:r><a:t>&#xB2E8;가 &#60;A&gt;</a:t></a:r></a:p></a:tbl></p:sld>"#;
        assert_eq!(words(&package(&[one, two])), "3분기 견적 & 일정 · 단가 <A>");
        assert_eq!(words(b"broken"), "");
    }
}
