pub struct Section {
    pub title: String,
    pub items: Vec<String>,
}

pub struct Release {
    pub version: String,
    pub date: String,
    pub sections: Vec<Section>,
}

pub fn releases() -> Vec<Release> {
    parse(include_str!("../../../CHANGELOG.md"))
}

fn parse(text: &str) -> Vec<Release> {
    let mut releases: Vec<Release> = Vec::new();
    let mut item: Option<String> = None;
    for line in text.lines() {
        if let Some((version, date)) = release_heading(line) {
            flush(&mut releases, &mut item);
            releases.push(Release { version, date, sections: Vec::new() });
        } else if let Some(title) = line.strip_prefix("### ") {
            flush(&mut releases, &mut item);
            if let Some(release) = releases.last_mut() {
                release.sections.push(Section { title: title.trim().to_owned(), items: Vec::new() });
            }
        } else if let Some(rest) = line.strip_prefix("- ") {
            flush(&mut releases, &mut item);
            item = Some(rest.trim().to_owned());
        } else if let Some(current) = item.as_mut()
            && line.starts_with(char::is_whitespace)
            && !line.trim().is_empty()
        {
            current.push(' ');
            current.push_str(line.trim());
        }
    }
    flush(&mut releases, &mut item);
    releases
}

fn release_heading(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("## [")?;
    let end = rest.find(']')?;
    let version = rest[..end].to_owned();
    let date = rest[end + 1..].trim().strip_prefix("- ").map(str::trim).unwrap_or_default().to_owned();
    Some((version, date))
}

fn flush(releases: &mut [Release], item: &mut Option<String>) {
    let Some(text) = item.take() else {
        return;
    };
    let text = text.replace('`', "");
    if let Some(section) = releases.last_mut().and_then(|release| release.sections.last_mut()) {
        section.items.push(text);
    }
}
