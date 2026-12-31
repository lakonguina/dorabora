//! Built-in catalog of categorized services, hideable cosmetic elements, and blocklist presets.

use serde::{Deserialize, Serialize};

pub const GITHUB_REPO: &str = "lakonguina/dorabora";

pub const DELAY_CHOICES_MINUTES: &[i64] = &[0, 5, 10, 20, 30, 60, 120, 360, 720, 1440];

pub const NITTER_SOURCE_URL: &str =
    "https://raw.githubusercontent.com/lakonguina/dorabora/main/blocklists/nitter.txt";
pub const BUNDLED_NITTER_LIST: &str = include_str!("../../blocklists/nitter.txt");

pub const REDLIB_SOURCE_URL: &str =
    "https://raw.githubusercontent.com/lakonguina/dorabora/main/blocklists/redlib.txt";
pub const BUNDLED_REDLIB_LIST: &str = include_str!("../../blocklists/redlib.txt");

pub const NSFW_BYPASSES_SOURCE_URL: &str =
    "https://raw.githubusercontent.com/lakonguina/dorabora/main/blocklists/nsfw-bypasses.txt";
pub const BUNDLED_NSFW_BYPASSES_LIST: &str = include_str!("../../blocklists/nsfw-bypasses.txt");

/// Canonical primary URL for the multi-country adult/NSFW mega-blocklist (~626,000+ root domains).
pub const ADULT_MEGALIST_PRIMARY_URL: &str = "https://nsfw.oisd.nl/domainswild2";

/// Upstream global + regional adult domain lists merged & refreshed every 24h:
/// - OISD NSFW (`nsfw.oisd.nl/domainswild2`, 506k+ wildcard root domains incl. UT1 Capitole France, updated hourly)
/// - HaGeZi NSFW (`hagezi/dns-blocklists`, 315k+ wildcard root domains across EU/Asia/RU/LATAM, updated every 8h)
/// - ShadowWhisperer Adult (`ShadowWhisperer/BlockLists`, 218k+ curated adult sites & mirrors)
/// - Dorabora NSFW Bypasses (`blocklists/nsfw-bypasses.txt`, uncensored metasearch, AI NSFW, leak hosts & scrapers)
pub const ADULT_MEGALIST_SOURCES: &[&str] = &[
    "https://nsfw.oisd.nl/domainswild2",
    "https://raw.githubusercontent.com/hagezi/dns-blocklists/main/wildcard/nsfw-onlydomains.txt",
    "https://raw.githubusercontent.com/ShadowWhisperer/BlockLists/master/Lists/Adult",
    NSFW_BYPASSES_SOURCE_URL,
];

/// Returns bundled offline domain text that supplements `source_url` even before remote refresh.
pub fn bundled_supplement_for_source(source_url: &str) -> Option<&'static str> {
    let trimmed = source_url.trim();
    if trimmed == NITTER_SOURCE_URL {
        Some(BUNDLED_NITTER_LIST)
    } else if trimmed == REDLIB_SOURCE_URL {
        Some(BUNDLED_REDLIB_LIST)
    } else if trimmed == NSFW_BYPASSES_SOURCE_URL
        || trimmed == ADULT_MEGALIST_PRIMARY_URL
        || is_legacy_stevenblack_adult_url(trimmed)
    {
        Some(BUNDLED_NSFW_BYPASSES_LIST)
    } else {
        None
    }
}

pub fn is_legacy_stevenblack_adult_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.starts_with("https://raw.githubusercontent.com/StevenBlack/hosts/")
        && trimmed.ends_with("-only/hosts")
        && !trimmed.ends_with("gambling-only/hosts")
        && !trimmed.ends_with("social-only/hosts")
        && !trimmed.ends_with("fakenews-only/hosts")
}

/// Canonical primary URL for the multi-country gambling & sports-betting mega-blocklist (~745,000+ root domains).
pub const GAMBLING_MEGALIST_PRIMARY_URL: &str =
    "https://raw.githubusercontent.com/hagezi/dns-blocklists/main/wildcard/gambling-onlydomains.txt";

pub const GAMBLING_MEGALIST_SOURCES: &[&str] = &[
    "https://raw.githubusercontent.com/hagezi/dns-blocklists/main/wildcard/gambling-onlydomains.txt",
    "https://raw.githubusercontent.com/StevenBlack/hosts/master/alternates/gambling-only/hosts",
];

pub const LEGACY_STEVENBLACK_GAMBLING_URL: &str =
    "https://raw.githubusercontent.com/StevenBlack/hosts/master/alternates/gambling-only/hosts";

/// Canonical categories shared across websites (`ServiceDef`), hideable filters (`ElementRule`),
/// and imported blocklists (`BlocklistPreset`).
pub const CATEGORY_ADULT: &str = "Adult & NSFW";
pub const CATEGORY_SOCIAL: &str = "Social & Feeds";
pub const CATEGORY_VIDEO: &str = "Video & Streaming";
pub const CATEGORY_GAMES: &str = "Video Games";
pub const CATEGORY_MESSAGING: &str = "Messaging";
pub const CATEGORY_DATING: &str = "Dating";
pub const CATEGORY_GAMBLING: &str = "Gambling";
pub const CATEGORY_SEARCH_AI: &str = "Search & AI";
pub const CATEGORY_SHOPPING: &str = "Shopping";
pub const CATEGORY_CUSTOM: &str = "Custom";

fn default_custom_category() -> String {
    CATEGORY_CUSTOM.into()
}

fn default_social_category() -> String {
    CATEGORY_SOCIAL.into()
}

/// Expands a blocklist `source_url` into one or more upstream HTTPS URLs to fetch and merge.
pub fn expand_blocklist_sources(source_url: &str) -> Vec<String> {
    let trimmed = source_url.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed == ADULT_MEGALIST_PRIMARY_URL || is_legacy_stevenblack_adult_url(trimmed) {
        return ADULT_MEGALIST_SOURCES
            .iter()
            .map(|u| (*u).to_string())
            .collect();
    }
    if trimmed == GAMBLING_MEGALIST_PRIMARY_URL || trimmed == LEGACY_STEVENBLACK_GAMBLING_URL {
        return GAMBLING_MEGALIST_SOURCES
            .iter()
            .map(|u| (*u).to_string())
            .collect();
    }
    trimmed
        .split(['|', '\n'])
        .map(str::trim)
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        .map(str::to_string)
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlocklistPreset {
    pub label: String,
    pub url: String,
    #[serde(default = "default_custom_category")]
    pub category: String,
}

pub fn blocklist_presets() -> Vec<BlocklistPreset> {
    vec![
        BlocklistPreset {
            label: "Adult & NSFW sites (Global list)".into(),
            url: ADULT_MEGALIST_PRIMARY_URL.into(),
            category: CATEGORY_ADULT.into(),
        },
        BlocklistPreset {
            label: "No gambling (Global mega-list)".into(),
            url: GAMBLING_MEGALIST_PRIMARY_URL.into(),
            category: CATEGORY_GAMBLING.into(),
        },
        BlocklistPreset {
            label: "No social".into(),
            url: "https://raw.githubusercontent.com/StevenBlack/hosts/master/alternates/social-only/hosts".into(),
            category: CATEGORY_SOCIAL.into(),
        },
    ]
}

pub fn format_delay(min: i64) -> String {
    if min <= 0 {
        "none".into()
    } else if min == 1 {
        "1 min (test)".into()
    } else if min < 60 {
        format!("{min} min")
    } else if min % 60 == 0 {
        format!("{} h", min / 60)
    } else {
        format!("{} h {}", min / 60, min % 60)
    }
}

/// One hideable surface on a site, backed by a bundled rule in `rules/<ext_id>/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElementRule {
    pub site: String,
    pub name: String,
    pub ext_id: String,
    #[serde(default = "default_social_category")]
    pub category: String,
}

impl ElementRule {
    pub fn new(site: &str, name: &str, ext_id: &str, category: &str) -> Self {
        Self {
            site: site.into(),
            name: name.into(),
            ext_id: ext_id.into(),
            category: category.into(),
        }
    }

    /// Stable id used as the enabled-set key and toggle key (e.g. `"x.com|Feed"`).
    pub fn id(&self) -> String {
        format!("{}|{}", self.site, self.name)
    }
}

pub fn element_catalog() -> Vec<ElementRule> {
    vec![
        // Search engines
        ElementRule::new(
            "google.com",
            "Strict SafeSearch (all search engines)",
            "safesearch",
            CATEGORY_ADULT,
        ),
        // X / Twitter
        ElementRule::new("x.com", "Feed", "feedx", CATEGORY_SOCIAL),
        ElementRule::new("x.com", "Right sidebar", "sidebarx", CATEGORY_SOCIAL),
        ElementRule::new("x.com", "Explore page", "xexplore", CATEGORY_SOCIAL),
        ElementRule::new(
            "x.com",
            "Sensitive content & search",
            "xsensitive",
            CATEGORY_ADULT,
        ),
        // YouTube
        ElementRule::new("youtube.com", "Home feed", "ytfeed", CATEGORY_VIDEO),
        ElementRule::new("youtube.com", "Thumbnails", "ytthumbs", CATEGORY_VIDEO),
        ElementRule::new("youtube.com", "Shorts", "ytshorts", CATEGORY_VIDEO),
        ElementRule::new("youtube.com", "Comments", "ytcomments", CATEGORY_VIDEO),
        ElementRule::new(
            "youtube.com",
            "Up-next sidebar",
            "ytrelated",
            CATEGORY_VIDEO,
        ),
        // Reddit
        ElementRule::new("reddit.com", "Home feed", "rdfeed", CATEGORY_SOCIAL),
        ElementRule::new(
            "reddit.com",
            "Mature (18+) & NSFW settings",
            "rdnsfw",
            CATEGORY_ADULT,
        ),
        // Instagram
        ElementRule::new("instagram.com", "Home feed", "igfeed", CATEGORY_SOCIAL),
        ElementRule::new(
            "instagram.com",
            "Explore page",
            "igexplore",
            CATEGORY_SOCIAL,
        ),
        ElementRule::new("instagram.com", "Reels page", "igreels", CATEGORY_SOCIAL),
        // TikTok
        ElementRule::new("tiktok.com", "For You feed", "ttforyou", CATEGORY_SOCIAL),
        // Facebook
        ElementRule::new("facebook.com", "Feed", "fbfeed", CATEGORY_SOCIAL),
        ElementRule::new("facebook.com", "Marketplace", "fbmarket", CATEGORY_SHOPPING),
    ]
}

pub fn elements_for(domain: &str) -> Vec<ElementRule> {
    element_catalog()
        .into_iter()
        .filter(|e| e.site == domain)
        .collect()
}

/// Built-in service definition template (cross-platform: Android packages + Linux app names).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceDef {
    pub id: String,
    pub label: String,
    pub packages: Vec<String>,
    #[serde(default)]
    pub linux_apps: Vec<String>,
    pub domain: Option<String>,
    #[serde(default = "default_custom_category")]
    pub category: String,
}

struct ServiceSeed {
    label: &'static str,
    packages: &'static [&'static str],
    linux_apps: &'static [&'static str],
    domain: Option<&'static str>,
    category: &'static str,
}

pub fn default_services() -> Vec<ServiceDef> {
    const ENTRIES: &[ServiceSeed] = &[
        // Adult & NSFW
        ServiceSeed {
            label: "OnlyFans",
            packages: &[],
            linux_apps: &[],
            domain: Some("onlyfans.com"),
            category: CATEGORY_ADULT,
        },
        ServiceSeed {
            label: "Fansly",
            packages: &[],
            linux_apps: &[],
            domain: Some("fansly.com"),
            category: CATEGORY_ADULT,
        },
        ServiceSeed {
            label: "Fanvue",
            packages: &[],
            linux_apps: &[],
            domain: Some("fanvue.com"),
            category: CATEGORY_ADULT,
        },
        ServiceSeed {
            label: "MYM",
            packages: &[],
            linux_apps: &[],
            domain: Some("mym.fans"),
            category: CATEGORY_ADULT,
        },
        ServiceSeed {
            label: "Pixiv",
            packages: &["jp.pxv.android"],
            linux_apps: &["pixiv"],
            domain: Some("pixiv.net"),
            category: CATEGORY_ADULT,
        },
        ServiceSeed {
            label: "DeviantArt",
            packages: &["com.deviantart.android.damobile"],
            linux_apps: &["deviantart"],
            domain: Some("deviantart.com"),
            category: CATEGORY_ADULT,
        },
        ServiceSeed {
            label: "Civitai",
            packages: &[],
            linux_apps: &[],
            domain: Some("civitai.com"),
            category: CATEGORY_ADULT,
        },
        ServiceSeed {
            label: "JanitorAI",
            packages: &[],
            linux_apps: &[],
            domain: Some("janitorai.com"),
            category: CATEGORY_ADULT,
        },
        ServiceSeed {
            label: "Chub AI",
            packages: &[],
            linux_apps: &[],
            domain: Some("chub.ai"),
            category: CATEGORY_ADULT,
        },
        ServiceSeed {
            label: "Archive of Our Own (AO3)",
            packages: &[],
            linux_apps: &[],
            domain: Some("archiveofourown.org"),
            category: CATEGORY_ADULT,
        },
        ServiceSeed {
            label: "Wattpad",
            packages: &["wp.wattpad"],
            linux_apps: &["wattpad"],
            domain: Some("wattpad.com"),
            category: CATEGORY_ADULT,
        },
        ServiceSeed {
            label: "Newgrounds",
            packages: &[],
            linux_apps: &[],
            domain: Some("newgrounds.com"),
            category: CATEGORY_ADULT,
        },
        ServiceSeed {
            label: "itch.io",
            packages: &[],
            linux_apps: &["itch"],
            domain: Some("itch.io"),
            category: CATEGORY_ADULT,
        },
        // Search & AI
        ServiceSeed {
            label: "Google",
            packages: &["com.google.android.googlequicksearchbox"],
            linux_apps: &[],
            domain: Some("google.com"),
            category: CATEGORY_SEARCH_AI,
        },
        ServiceSeed {
            label: "ChatGPT",
            packages: &["com.openai.chatgpt"],
            linux_apps: &["chatgpt"],
            domain: Some("chatgpt.com"),
            category: CATEGORY_SEARCH_AI,
        },
        // Social & Feeds
        ServiceSeed {
            label: "Instagram",
            packages: &["com.instagram.android"],
            linux_apps: &["instagram"],
            domain: Some("instagram.com"),
            category: CATEGORY_SOCIAL,
        },
        ServiceSeed {
            label: "TikTok",
            packages: &["com.zhiliaoapp.musically", "com.ss.android.ugc.trill"],
            linux_apps: &["tiktok"],
            domain: Some("tiktok.com"),
            category: CATEGORY_SOCIAL,
        },
        ServiceSeed {
            label: "Snapchat",
            packages: &["com.snapchat.android"],
            linux_apps: &["snapchat"],
            domain: Some("snapchat.com"),
            category: CATEGORY_SOCIAL,
        },
        ServiceSeed {
            label: "Twitter / X",
            packages: &["com.twitter.android"],
            linux_apps: &["twitter"],
            domain: Some("x.com"),
            category: CATEGORY_SOCIAL,
        },
        ServiceSeed {
            label: "Reddit",
            packages: &["com.reddit.frontpage"],
            linux_apps: &["reddit"],
            domain: Some("reddit.com"),
            category: CATEGORY_SOCIAL,
        },
        ServiceSeed {
            label: "Facebook",
            packages: &["com.facebook.katana", "com.facebook.lite"],
            linux_apps: &["facebook"],
            domain: Some("facebook.com"),
            category: CATEGORY_SOCIAL,
        },
        ServiceSeed {
            label: "Threads",
            packages: &["com.instagram.barcelona"],
            linux_apps: &["threads"],
            domain: Some("threads.net"),
            category: CATEGORY_SOCIAL,
        },
        ServiceSeed {
            label: "BeReal",
            packages: &["com.bereal.ft"],
            linux_apps: &["bereal"],
            domain: Some("bereal.com"),
            category: CATEGORY_SOCIAL,
        },
        ServiceSeed {
            label: "Pinterest",
            packages: &["com.pinterest"],
            linux_apps: &["pinterest"],
            domain: Some("pinterest.com"),
            category: CATEGORY_SOCIAL,
        },
        ServiceSeed {
            label: "LinkedIn",
            packages: &["com.linkedin.android"],
            linux_apps: &["linkedin"],
            domain: Some("linkedin.com"),
            category: CATEGORY_SOCIAL,
        },
        ServiceSeed {
            label: "Bluesky",
            packages: &["xyz.blueskyweb.app"],
            linux_apps: &["bluesky"],
            domain: Some("bsky.app"),
            category: CATEGORY_SOCIAL,
        },
        ServiceSeed {
            label: "Tumblr",
            packages: &["com.tumblr"],
            linux_apps: &["tumblr"],
            domain: Some("tumblr.com"),
            category: CATEGORY_SOCIAL,
        },
        // Messaging
        ServiceSeed {
            label: "Discord",
            packages: &["com.discord"],
            linux_apps: &["discord", "vesktop", "webcord"],
            domain: Some("discord.com"),
            category: CATEGORY_MESSAGING,
        },
        ServiceSeed {
            label: "Telegram",
            packages: &["org.telegram.messenger", "org.thunderdog.challegram"],
            linux_apps: &["telegram-desktop", "org.telegram.desktop"],
            domain: Some("telegram.org"),
            category: CATEGORY_MESSAGING,
        },
        ServiceSeed {
            label: "WhatsApp",
            packages: &["com.whatsapp", "com.whatsapp.w4b"],
            linux_apps: &["whatsapp-for-linux", "zapzap", "whatsie"],
            domain: Some("whatsapp.com"),
            category: CATEGORY_MESSAGING,
        },
        ServiceSeed {
            label: "Messenger",
            packages: &["com.facebook.orca"],
            linux_apps: &["caprine", "messenger"],
            domain: Some("messenger.com"),
            category: CATEGORY_MESSAGING,
        },
        // Video & Streaming
        ServiceSeed {
            label: "YouTube",
            packages: &["com.google.android.youtube"],
            linux_apps: &["freetube"],
            domain: Some("youtube.com"),
            category: CATEGORY_VIDEO,
        },
        ServiceSeed {
            label: "YouTube Music",
            packages: &["com.google.android.apps.youtube.music"],
            linux_apps: &["youtube-music"],
            domain: Some("music.youtube.com"),
            category: CATEGORY_VIDEO,
        },
        ServiceSeed {
            label: "Twitch",
            packages: &["tv.twitch.android.app"],
            linux_apps: &["twitch", "chatterino"],
            domain: Some("twitch.tv"),
            category: CATEGORY_VIDEO,
        },
        ServiceSeed {
            label: "Kick",
            packages: &["com.kick.mobile"],
            linux_apps: &["kick"],
            domain: Some("kick.com"),
            category: CATEGORY_VIDEO,
        },
        ServiceSeed {
            label: "Netflix",
            packages: &["com.netflix.mediaclient"],
            linux_apps: &["netflix"],
            domain: Some("netflix.com"),
            category: CATEGORY_VIDEO,
        },
        ServiceSeed {
            label: "Prime Video",
            packages: &["com.amazon.avod.thirdpartyclient"],
            linux_apps: &["primevideo"],
            domain: Some("primevideo.com"),
            category: CATEGORY_VIDEO,
        },
        ServiceSeed {
            label: "Disney+",
            packages: &["com.disney.disneyplus"],
            linux_apps: &["disneyplus"],
            domain: Some("disneyplus.com"),
            category: CATEGORY_VIDEO,
        },
        ServiceSeed {
            label: "Crunchyroll",
            packages: &["com.crunchyroll.crunchyroid"],
            linux_apps: &["crunchyroll"],
            domain: Some("crunchyroll.com"),
            category: CATEGORY_VIDEO,
        },
        ServiceSeed {
            label: "Spotify",
            packages: &["com.spotify.music"],
            linux_apps: &["spotify"],
            domain: Some("spotify.com"),
            category: CATEGORY_VIDEO,
        },
        // Dating
        ServiceSeed {
            label: "Tinder",
            packages: &["com.tinder"],
            linux_apps: &["tinder"],
            domain: Some("tinder.com"),
            category: CATEGORY_DATING,
        },
        ServiceSeed {
            label: "Bumble",
            packages: &["com.bumble.app"],
            linux_apps: &["bumble"],
            domain: Some("bumble.com"),
            category: CATEGORY_DATING,
        },
        ServiceSeed {
            label: "Hinge",
            packages: &["co.hinge.app"],
            linux_apps: &["hinge"],
            domain: Some("hinge.co"),
            category: CATEGORY_DATING,
        },
        // Video Games
        ServiceSeed {
            label: "Steam",
            packages: &[
                "com.valvesoftware.android.steam.community",
                "com.valvesoftware.steamlink",
            ],
            linux_apps: &["steam"],
            domain: Some("steampowered.com"),
            category: CATEGORY_GAMES,
        },
        ServiceSeed {
            label: "League of Legends",
            packages: &["com.riotgames.league.wildrift"],
            linux_apps: &["leagueclient", "leagueoflegends"],
            domain: Some("leagueoflegends.com"),
            category: CATEGORY_GAMES,
        },
        ServiceSeed {
            label: "Valorant",
            packages: &["com.riotgames.mobile.leagueconnect"],
            linux_apps: &["valorant"],
            domain: Some("playvalorant.com"),
            category: CATEGORY_GAMES,
        },
        ServiceSeed {
            label: "Riot Client",
            packages: &["com.riotgames.legendsofruneterra"],
            linux_apps: &["riotclientservices"],
            domain: Some("riotgames.com"),
            category: CATEGORY_GAMES,
        },
        ServiceSeed {
            label: "Epic Games",
            packages: &["com.epicgames.portal", "com.epicgames.fortnite"],
            linux_apps: &["heroic", "epicgameslauncher"],
            domain: Some("epicgames.com"),
            category: CATEGORY_GAMES,
        },
        ServiceSeed {
            label: "Battle.net",
            packages: &["com.blizzard.messenger"],
            linux_apps: &["battlenet"],
            domain: Some("battle.net"),
            category: CATEGORY_GAMES,
        },
        ServiceSeed {
            label: "Lutris",
            packages: &[],
            linux_apps: &["lutris", "net.lutris.Lutris"],
            domain: Some("lutris.net"),
            category: CATEGORY_GAMES,
        },
        ServiceSeed {
            label: "Roblox",
            packages: &["com.roblox.client"],
            linux_apps: &["sober", "vinegar", "roblox-player"],
            domain: Some("roblox.com"),
            category: CATEGORY_GAMES,
        },
        ServiceSeed {
            label: "Minecraft",
            packages: &["com.mojang.minecraftpe"],
            linux_apps: &["minecraft-launcher", "prismlauncher"],
            domain: Some("minecraft.net"),
            category: CATEGORY_GAMES,
        },
        ServiceSeed {
            label: "Brawl Stars",
            packages: &["com.supercell.brawlstars"],
            linux_apps: &["brawlstars"],
            domain: Some("supercell.com"),
            category: CATEGORY_GAMES,
        },
        ServiceSeed {
            label: "Clash Royale",
            packages: &["com.supercell.clashroyale"],
            linux_apps: &["clashroyale"],
            domain: Some("clashroyale.com"),
            category: CATEGORY_GAMES,
        },
        ServiceSeed {
            label: "Clash of Clans",
            packages: &["com.supercell.clashofclans"],
            linux_apps: &["clashofclans"],
            domain: Some("clashofclans.com"),
            category: CATEGORY_GAMES,
        },
        ServiceSeed {
            label: "Genshin Impact",
            packages: &["com.miHoYo.GenshinImpact"],
            linux_apps: &["an-anime-game-launcher", "genshinimpact"],
            domain: Some("genshin.hoyoverse.com"),
            category: CATEGORY_GAMES,
        },
        ServiceSeed {
            label: "Call of Duty Mobile",
            packages: &["com.activision.callofduty.shooter"],
            linux_apps: &["callofduty"],
            domain: Some("callofduty.com"),
            category: CATEGORY_GAMES,
        },
        ServiceSeed {
            label: "PUBG Mobile",
            packages: &["com.tencent.ig"],
            linux_apps: &["pubg"],
            domain: Some("pubg.com"),
            category: CATEGORY_GAMES,
        },
        ServiceSeed {
            label: "Chess.com",
            packages: &["com.chess"],
            linux_apps: &["chess"],
            domain: Some("chess.com"),
            category: CATEGORY_GAMES,
        },
        // Gambling
        ServiceSeed {
            label: "Winamax",
            packages: &["fr.winamax.android"],
            linux_apps: &["winamax"],
            domain: Some("winamax.fr"),
            category: CATEGORY_GAMBLING,
        },
        ServiceSeed {
            label: "Betclic",
            packages: &["com.betclic.sport"],
            linux_apps: &["betclic"],
            domain: Some("betclic.fr"),
            category: CATEGORY_GAMBLING,
        },
        ServiceSeed {
            label: "Unibet",
            packages: &["com.unibet.unibetpro"],
            linux_apps: &["unibet"],
            domain: Some("unibet.fr"),
            category: CATEGORY_GAMBLING,
        },
        ServiceSeed {
            label: "PokerStars",
            packages: &[
                "com.pyrsoftware.pokerstars.fr",
                "com.pyrsoftware.pokerstars.net",
            ],
            linux_apps: &["pokerstars"],
            domain: Some("pokerstars.com"),
            category: CATEGORY_GAMBLING,
        },
    ];

    ENTRIES
        .iter()
        .map(|entry| {
            let id = entry.domain.map(str::to_string).unwrap_or_else(|| {
                entry
                    .packages
                    .first()
                    .or_else(|| entry.linux_apps.first())
                    .copied()
                    .unwrap_or(entry.label)
                    .to_string()
            });
            ServiceDef {
                id,
                label: entry.label.to_string(),
                packages: entry.packages.iter().map(|s| (*s).to_string()).collect(),
                linux_apps: entry.linux_apps.iter().map(|s| (*s).to_string()).collect(),
                domain: entry.domain.map(str::to_string),
                category: entry.category.to_string(),
            }
        })
        .collect()
}
