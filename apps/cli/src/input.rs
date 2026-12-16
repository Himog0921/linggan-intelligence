use super::*;
use std::io::{self, Read};
pub fn stdin() -> Result<String> {
    let mut s = String::new();
    io::stdin()
        .read_to_string(&mut s)
        .map_err(|_| bad("标准输入读取失败"))?;
    Ok(s.trim().into())
}
pub fn extract(text: &str) -> Result<url::Url> {
    let mut u = single_link(text)?;
    let path = u.path().trim_matches('/');
    let id = path
        .strip_prefix("explore/")
        .or_else(|| path.strip_prefix("discovery/item/"))
        .or_else(|| path.strip_prefix("search_result/"));
    if path.is_empty()
        || u.host_str().unwrap().ends_with("xiaohongshu.com")
            && !id.is_some_and(|s| s.len() == 24 && s.chars().all(|c| c.is_ascii_hexdigit()))
    {
        return Err(bad("需要一条笔记链接，作者主页请使用 targets add"));
    }
    // Search cards can carry a signed detail locator. Use the same route as the browser producer.
    if u.host_str().unwrap().ends_with("xiaohongshu.com")
        && let Some(note) = path.strip_prefix("search_result/")
    {
        u.set_path(&format!("/discovery/item/{note}"));
    }
    Ok(u)
}
pub fn single_link(text: &str) -> Result<url::Url> {
    let mut links = Vec::new();
    for (start, _) in text
        .match_indices("https://")
        .chain(text.match_indices("http://"))
    {
        let raw = text[start..]
            .split(|c: char| {
                c.is_whitespace() || "。，！？；：、【】（）〈〉《》“”‘’<>\"'".contains(c)
            })
            .next()
            .unwrap_or("")
            .trim_end_matches(['.', ',', '!', ')', ']', ';']);
        if let Ok(u) = url::Url::parse(raw)
            && matches!(
                u.host_str(),
                Some(
                    "www.xiaohongshu.com"
                        | "xiaohongshu.com"
                        | "xhslink.com"
                        | "www.xhslink.com"
                        | "xhslink.cn"
                        | "www.xhslink.cn"
                )
            )
            && !links.contains(&u)
        {
            links.push(u)
        }
    }
    if links.len() != 1 {
        return Err(bad("请提供唯一一条小红书分享链接"));
    }
    Ok(links.remove(0))
}
pub fn seconds(v: &str) -> Result<u64> {
    let (n, m) = match v.chars().last() {
        Some('s') => (&v[..v.len() - 1], 1),
        Some('m') => (&v[..v.len() - 1], 60),
        Some('h') => (&v[..v.len() - 1], 3600),
        _ => (v, 1),
    };
    n.parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(m))
        .filter(|n| *n > 0)
        .ok_or_else(|| bad("时间应为正数，支持 s、m、h"))
}
pub fn collect_input(cmd: &Cmd) -> Result<Option<Value>> {
    let Cmd::Works(Works::Collect {
        link,
        stdin: pipe,
        work,
        l1,
        add_author,
        refresh,
        ..
    }) = cmd
    else {
        return Ok(None);
    };
    let raw = if *pipe { Some(stdin()?) } else { link.clone() };
    let url = raw.as_deref().map(extract).transpose()?;
    Ok(Some(
        json!({"link":url.as_ref().map(|v|v.as_str()),"workRef":work,"l1":l1,"addAuthor":add_author,"refresh":refresh}),
    ))
}
