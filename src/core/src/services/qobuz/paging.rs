use std::future::Future;

use serde_json::Value;

use crate::errors::MhResult;

pub const TRACK_PAGE: &str = "500";

const MAX_PAGES: usize = 40;

fn items_of(body: &Value) -> Vec<Value> {
    body.pointer("/tracks/items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

pub async fn all_track_items<F, Fut>(first: &Value, mut page_at: F) -> MhResult<Vec<Value>>
where
    F: FnMut(usize) -> Fut,
    Fut: Future<Output = MhResult<Value>>,
{
    let total = first
        .pointer("/tracks/total")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let mut items = items_of(first);
    for _ in 0..MAX_PAGES {
        if items.len() >= total {
            break;
        }
        let page = items_of(&page_at(items.len()).await?);
        if page.is_empty() {
            break;
        }
        items.extend(page);
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn page(ids: std::ops::Range<u32>, total: u32) -> Value {
        let items: Vec<Value> = ids.map(|id| json!({ "id": id })).collect();
        json!({ "tracks": { "total": total, "items": items } })
    }

    #[tokio::test]
    async fn reads_every_page_up_to_the_total() {
        let first = page(0..500, 1203);
        let mut asked = Vec::new();
        let items = all_track_items(&first, |offset| {
            asked.push(offset);
            let end = (offset as u32 + 500).min(1203);
            async move { Ok(page(offset as u32..end, 1203)) }
        })
        .await
        .unwrap();
        assert_eq!(items.len(), 1203);
        assert_eq!(asked, vec![500, 1000]);
        assert_eq!(items[1202]["id"], 1202);
    }

    #[tokio::test]
    async fn a_short_first_page_is_all_there_is() {
        let first = page(0..12, 12);
        let items = all_track_items(&first, |_| async { panic!("no second request") })
            .await
            .unwrap();
        assert_eq!(items.len(), 12);
    }

    #[tokio::test]
    async fn an_empty_page_ends_the_read_even_below_the_total() {
        let first = page(0..500, 900);
        let items = all_track_items(&first, |_| async { Ok(page(0..0, 900)) })
            .await
            .unwrap();
        assert_eq!(items.len(), 500);
    }
}
