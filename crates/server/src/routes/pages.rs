//! Reading the page a list route is asked for, and reading it again smaller until its answer fits
//! the limit of a list's answer.

use std::future::Future;

use yw_app::AppError;
use yw_app::paging::{Page, PageSize, PagingError};

use crate::error::ApiError;
use crate::fields::parse;
use crate::views::items::{ListPage, bytes_of};

/// The page a query asks for: `limit` entries (the default when absent) after `cursor` (from the
/// start when absent).
///
/// # Errors
/// `invalid_request` naming `limit` for a size that is not 1 to 100, or `cursor` for a cursor the
/// list did not give.
pub fn asked<C>(
    limit: Option<&str>,
    cursor: Option<&str>,
    parse_cursor: impl FnOnce(&str) -> Result<C, PagingError>,
) -> Result<Page<C>, ApiError> {
    let size = match limit {
        None => PageSize::default(),
        Some(text) => parse("limit", text, |text| {
            text.trim()
                .parse::<usize>()
                .map_err(|_| PagingError::PageSize)
                .and_then(PageSize::new)
        })?,
    };
    Ok(match cursor {
        None => Page::first(size),
        Some(text) => Page::after(parse("cursor", text, parse_cursor)?, size),
    })
}

/// The page `read` answers for `page`, trimmed to `limit` bytes; one that still does not fit is
/// read again holding fewer entries, in proportion to how far it is over, and says it was
/// shrunk. Its cursor is the one of the smaller page, so the next page starts after the last
/// entry it holds. A page of one entry is answered as it is.
///
/// # Errors
/// The answer for the use case's failure.
pub async fn fitted<C, P, F, Fut>(page: Page<C>, limit: usize, read: F) -> Result<P, ApiError>
where
    C: Clone,
    P: ListPage,
    F: Fn(Page<C>) -> Fut,
    Fut: Future<Output = Result<P, AppError>>,
{
    let asked = page.size.get();
    let mut size = page.size;
    loop {
        let mut answer = read(Page {
            after: page.after.clone(),
            size,
        })
        .await?;
        answer.trim(limit);
        let bytes = bytes_of(&answer);
        let entries = answer.entries();
        if bytes <= limit || entries <= 1 {
            if size.get() < asked {
                answer.mark_shrunk();
            }
            return Ok(answer);
        }
        let smaller = (entries.saturating_mul(limit) / bytes).clamp(1, entries - 1);
        size = PageSize::new(smaller).map_err(|_| ApiError::internal())?;
    }
}
