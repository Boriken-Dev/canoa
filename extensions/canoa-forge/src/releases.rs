use canoa::content::http::{DOCUMENT_BYTES, Read, at, hex_digest, next_query};
use canoa::content::{
    Delivery, EntryKind, ListEntry, ListRequest, Listing, OpenRequest, Opened, Refusal,
    RefusalKind, Resolved, Stat, Target, is_component,
};
use serde::Deserialize;
use url::Url;

use crate::address::Address;

#[derive(Deserialize)]
struct Release {
    id: u64,
    tag_name: String,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    content_type: Option<String>,
    digest: Option<String>,
}

fn release_url(address: &Address, tag: &str) -> Url {
    if tag == "latest" {
        address.api(&["releases", "latest"])
    } else {
        address.api(&["releases", "tags", tag])
    }
}

fn release(read: &Read, address: &Address) -> Result<Release, Refusal> {
    let tag = &address.path[0];
    let (release, _) = read.json::<Release>(&release_url(address, tag))?;
    if !is_component(&release.tag_name) || (tag != "latest" && tag != &release.tag_name) {
        return Err(read.refusal(
            RefusalKind::BadReply,
            "the API returned an invalid release tag",
        ));
    }
    Ok(release)
}

fn asset_page(
    read: &Read,
    address: &Address,
    release: &Release,
    page: usize,
    count: u32,
) -> Result<(Vec<Asset>, Option<String>), Refusal> {
    let mut url = address.api(&["releases", &release.id.to_string(), "assets"]);
    paginate(&mut url, page, count);
    let (assets, headers) = read.json(&url)?;
    Ok((assets, next_query(&headers, &url, "page")))
}

fn paginate(url: &mut Url, page: usize, count: u32) {
    url.query_pairs_mut()
        .append_pair("per_page", &count.min(100).to_string())
        .append_pair("page", &page.to_string());
}

fn asset(read: &Read, address: &Address, release: &Release, name: &str) -> Result<Asset, Refusal> {
    let mut page = 1;
    for _ in 0..100 {
        let (assets, next) = asset_page(read, address, release, page, 100)?;
        if let Some(asset) = assets.into_iter().find(|asset| asset.name == name) {
            return Ok(asset);
        }
        let Some(next) = next else {
            return Err(read.refusal(
                RefusalKind::NotFound,
                "the release has no asset with that name",
            ));
        };
        let next = crate::offset(read, Some(&next))?;
        if next <= page {
            return Err(read.refusal(RefusalKind::BadReply, "the asset page did not advance"));
        }
        page = next;
    }
    Err(read.refusal(RefusalKind::TooLarge, "the release exceeded the page limit"))
}

fn asset_stat(asset: Asset, tag: &str, immutable: bool) -> Stat {
    let mut stat = Stat::file().sized(asset.size);
    stat.content_type = asset.content_type;
    stat.ranges = true;
    stat.revision = Some(tag.to_owned());
    stat.immutable = immutable;
    if let Some(hash) = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .filter(|digest| hex_digest(digest, 64))
    {
        stat.digests.push(canoa::content::Digest::published(
            "sha256",
            hash.to_ascii_lowercase(),
        ));
    }
    stat
}

pub(crate) fn stat(read: &Read, address: &Address) -> Result<Stat, Refusal> {
    if address.path.is_empty() {
        read.get(&address.api(&[]), "application/json", DOCUMENT_BYTES)?;
        return Ok(Stat::dir());
    }
    let release = release(read, address)?;
    let immutable = address.path[0] != "latest";
    if let Some(name) = address.path.get(1) {
        let asset = asset(read, address, &release, name)?;
        return Ok(asset_stat(asset, &release.tag_name, immutable));
    }
    let mut stat = Stat::dir();
    stat.revision = Some(release.tag_name);
    stat.immutable = immutable;
    Ok(stat)
}

pub(crate) fn list(
    read: &Read,
    address: &Address,
    request: &ListRequest,
) -> Result<Listing, Refusal> {
    if request.max_entries == 0 {
        return Ok(Listing::default());
    }
    if address.path.len() > 1 {
        return Err(read.refusal(RefusalKind::NotFound, "a release asset has no children"));
    }
    let page = crate::offset(read, request.cursor.as_deref())?.max(1);
    let (entries, next) = if address.path.is_empty() {
        let mut url = address.api(&["releases"]);
        paginate(&mut url, page, request.max_entries);
        let (releases, headers) = read.json::<Vec<Release>>(&url)?;
        let entries = releases
            .into_iter()
            .filter(|release| is_component(&release.tag_name))
            .map(|release| ListEntry::new(release.tag_name, EntryKind::Dir))
            .collect::<Vec<_>>();
        (entries, next_query(&headers, &url, "page"))
    } else {
        let release = release(read, address)?;
        let (assets, next) = asset_page(read, address, &release, page, request.max_entries)?;
        let entries = assets
            .into_iter()
            .filter(|asset| is_component(&asset.name))
            .map(|asset| {
                let mut entry = ListEntry::new(&asset.name, EntryKind::File);
                entry.stat = Some(asset_stat(
                    asset,
                    &release.tag_name,
                    address.path[0] != "latest",
                ));
                entry
            })
            .collect::<Vec<_>>();
        (entries, next)
    };
    let mut listing = Listing::of(
        entries
            .into_iter()
            .take(request.max_entries as usize)
            .collect(),
    );
    listing.next = next.filter(|next| next.parse::<usize>().is_ok_and(|next| next > page));
    Ok(listing)
}

pub(crate) fn open(
    read: &Read,
    address: &Address,
    request: &OpenRequest,
) -> Result<Opened, Refusal> {
    if let [_, name] = address.path.as_slice() {
        let release = release(read, address)?;
        let asset = asset(read, address, &release, name)?;
        let stat = asset_stat(asset, &release.tag_name, address.path[0] != "latest");
        let url = at(
            &address.site,
            &[
                &address.owner,
                &address.repo,
                "releases",
                "download",
                &release.tag_name,
                name,
            ],
        );
        return crate::deliver(read, request, stat, &url, "application/octet-stream");
    }
    // The release document carries metadata used by catalog generators as well as the assets' names.
    let url = address.path.first().map_or_else(
        || {
            let mut url = address.api(&["releases"]);
            paginate(&mut url, 1, 100);
            url
        },
        |tag| release_url(address, tag),
    );
    let max = request
        .max_inline
        .min(request.max_bytes)
        .min(DOCUMENT_BYTES);
    let reply = read.get(&url, "application/json", max)?;
    if address.path.is_empty() {
        serde_json::from_slice::<Vec<Release>>(&reply.body).map_err(|_| {
            read.refusal(
                RefusalKind::BadReply,
                "the API did not return a release list",
            )
        })?;
    } else {
        serde_json::from_slice::<Release>(&reply.body)
            .map_err(|_| read.refusal(RefusalKind::BadReply, "the API did not return a release"))?;
    }
    let mut stat = Stat::file();
    stat.content_type = Some("application/json".to_owned());
    Ok(Opened::new(
        stat.sized(reply.body.len() as u64),
        Delivery::inline(reply.body),
    ))
}

pub(crate) fn resolve(
    read: &Read,
    address: &Address,
    target: &Target,
) -> Result<Resolved, Refusal> {
    let release = release(read, address)?;
    let invalid_tag = || {
        read.refusal(
            RefusalKind::BadReply,
            "the API returned an invalid release tag",
        )
    };
    let mut base = guamo::Uri::parse(&target.uri)
        .map_err(|_| invalid_tag())?
        .without_query();
    for _ in 0..address.path.len() {
        base = base.parent().ok_or_else(invalid_tag)?;
    }
    let uri = base
        .child(&release.tag_name)
        .and_then(|uri| match address.path.get(1) {
            Some(name) => uri.child(name),
            None => Ok(uri),
        })
        .map_err(|_| invalid_tag())?;
    Ok(Resolved::new(uri.as_str(), release.tag_name, true))
}
