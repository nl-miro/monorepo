//! Dispatch contextual HTML downloads to their owning retailer crate.
use retailer_sauce::html_context::HtmlContextError;
use retailer_sauce::initial_fill::RequestedContext;
use retailer_sauce::prelude::MarketContext;
use retailers_anker::html_context as anker;
use retailers_minisforum::html_context as minisforum;
use retailers_ugreen::html_context as ugreen;
use shared::retailer::RetailerCode;

/// Canadian sitemaps already identify the language of each product URL.
pub fn matches_sitemap_context(
    retailer: RetailerCode,
    url: &str,
    requested: &RequestedContext,
) -> Result<bool, HtmlContextError> {
    if retailer == RetailerCode::AnkerCa {
        return anker::matches_canadian_locale(url, requested);
    }

    Ok(true)
}

pub fn select_url(
    retailer: RetailerCode,
    url: &str,
    requested: &RequestedContext,
) -> Result<String, HtmlContextError> {
    if anker::supports(retailer) {
        return anker::select_url(retailer, url, requested);
    }
    if minisforum::supports(retailer) {
        return minisforum::select_url(retailer, url, requested);
    }
    if ugreen::supports(retailer) {
        return ugreen::select_url(retailer, url, requested);
    }

    Err(HtmlContextError::Unsupported)
}
pub fn resolve_context(
    retailer: RetailerCode,
    body: &str,
    requested: &RequestedContext,
) -> Result<Option<MarketContext>, HtmlContextError> {
    if anker::supports(retailer) {
        return anker::resolve_context(retailer, body, requested);
    }
    if minisforum::supports(retailer) {
        return minisforum::resolve_context(retailer, body, requested);
    }
    if ugreen::supports(retailer) {
        return ugreen::resolve_context(retailer, body, requested);
    }

    Err(HtmlContextError::Unsupported)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load_retailer_config;
    use retailer_sauce::prelude::Language;
    #[test]
    fn supported_html_storefronts_select_and_validate_their_context() {
        for (retailer, currency) in [
            (RetailerCode::AnkerAu, "AUD"),
            (RetailerCode::AnkerItalyCom, "EUR"),
            (RetailerCode::AnkerKr, "KRW"),
            (RetailerCode::UgreenNasAu, "AUD"),
        ] {
            let config = load_retailer_config(retailer).unwrap();
            let contexts = config.initial_fill_contexts().unwrap();
            assert_eq!(contexts.len(), 1, "aliases must collapse for {retailer:?}");
            let requested = &contexts[0];
            let url = format!(
                "{}/products/test",
                config.storefront_url().trim_end_matches('/')
            );
            assert_eq!(select_url(retailer, &url, requested).unwrap(), url);
            let body = format!(
                "<html lang='{}'><script>Shopify.country = \"{}\";</script><meta property='product:price:currency' content='{currency}'>",
                requested.language.as_str(),
                requested.country.unwrap().as_str()
            );
            let resolved = resolve_context(retailer, &body, requested)
                .unwrap()
                .unwrap();
            assert_eq!(resolved.currency().as_str(), currency);
            assert_eq!(resolved.country(), requested.country.unwrap());
            assert!(resolve_context(retailer, "<html lang='xx-US'>", requested).is_err());
            assert!(
                resolve_context(retailer, "<html>", requested)
                    .unwrap()
                    .is_none()
            );
            assert!(
                select_url(retailer, "https://foreign.example/products/test", requested).is_err()
            );
            let mut unsupported = requested.clone();
            unsupported.language = Language::HR;
            assert!(select_url(retailer, &url, &unsupported).is_err());
        }
    }
}
