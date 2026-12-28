//! Which links of trailers the app hands to `yt-dlp`: only videos of `YouTube` and Vimeo.

/// The link built anew from the site and the key of the video, so that nothing else of `url` gets through: it can come
/// from a foreign NFO file.
pub fn watch_link(url: &str) -> Option<String> {
    if let Some(call) = url.strip_prefix("plugin://plugin.video.youtube/") {
        return youtube(parameter(call, "video_id").or_else(|| parameter(call, "videoid"))?);
    }
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let (host, path) = rest.split_once('/')?;
    match host.strip_prefix("www.").or_else(|| host.strip_prefix("m.")).unwrap_or(host) {
        "youtube.com" if path.starts_with("watch?") => youtube(parameter(path, "v")?),
        "youtube.com" => youtube(path.strip_prefix("embed/")?),
        "youtu.be" => youtube(path),
        "vimeo.com" => {
            let key = first_part(path);
            let is_key = (1..=12).contains(&key.len()) && key.bytes().all(|byte| byte.is_ascii_digit());
            is_key.then(|| format!("https://vimeo.com/{key}"))
        }
        _ => None,
    }
}

fn youtube(key: &str) -> Option<String> {
    let key = first_part(key);
    let is_key = key.len() == 11 && key.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte));
    is_key.then(|| format!("https://www.youtube.com/watch?v={key}"))
}

fn first_part(text: &str) -> &str {
    text.split(['/', '?', '&', '#']).next().unwrap_or_default()
}

fn parameter<'a>(url: &'a str, name: &str) -> Option<&'a str> {
    let query = url.split_once('?')?.1;
    query.split('&').find_map(|pair| pair.split_once('=').filter(|(known, _)| *known == name)).map(|(_, value)| value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_videos_of_known_sites_get_through() {
        let video = Some("https://www.youtube.com/watch?v=eog-IG53_is");
        for url in [
            "https://www.youtube.com/watch?v=eog-IG53_is",
            "http://m.youtube.com/watch?list=PL1&v=eog-IG53_is#t=1",
            "https://youtu.be/eog-IG53_is?t=3",
            "https://www.youtube.com/embed/eog-IG53_is",
            "plugin://plugin.video.youtube/play/?video_id=eog-IG53_is",
            "plugin://plugin.video.youtube/?action=play_video&videoid=eog-IG53_is",
        ] {
            assert_eq!(watch_link(url).as_deref(), video, "{url}");
        }
        assert_eq!(watch_link("https://vimeo.com/76979871").as_deref(), Some("https://vimeo.com/76979871"));
        for url in [
            "https://youtube.com.evil.test/watch?v=eog-IG53_is",
            "https://user@youtube.com/watch?v=eog-IG53_is",
            "https://www.youtube.com/watch?v=--exec=evil1",
            "https://www.youtube.com/playlist?list=eog-IG53_is",
            "https://vimeo.com/channels/staff",
            "file:///etc/passwd",
            "https://example.com/trailer.mp4",
            "--exec",
            "",
        ] {
            assert_eq!(watch_link(url), None, "{url}");
        }
    }
}
