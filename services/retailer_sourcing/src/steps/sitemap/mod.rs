//! Sitemap discovery.
//!
//! Crawls a retailer's sitemaps and sorts every page URL they list into
//! products, catalogs, content and the rest. Three feature slices run in
//! sequence, each started by the previous one's event:
//!
//! 1. [`_02_retrieve_sitemap`] fetches the root sitemaps and every child sitemap.
//! 2. [`_04_process_sitemap`] parses the stored files into one sitemap tree.
//! 3. [`_06_consolidate_sitemap`] sorts each URL in the tree by kind of page, using
//!    the retailer's rules.
//!
//! This module holds the domain shared by the slices. Other contexts may only
//! use [`prelude`].

pub mod prelude;

#[path = "02_retrieve_sitemap/mod.rs"]
mod _02_retrieve_sitemap;
#[path = "04_process_sitemap/mod.rs"]
mod _04_process_sitemap;
#[path = "06_consolidate_sitemap/mod.rs"]
mod _06_consolidate_sitemap;

/// The retailer registry: each retailer's root sitemaps and link rules.
#[derive(Debug, Clone, Copy, Default)]
struct Retailers;
