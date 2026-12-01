/* snesforge site behaviour
   - renders the latest GitHub release as per-platform download cards
   - highlights the visitor's platform
   - copies SHA-256 checksums
   - mobile navigation
   No dependencies, no build step, works from file:// except for the API fetch
   (GitHub requires https for that) and the clipboard API fallback. */

(function () {
  "use strict";

  var API_URL = "https://api.github.com/repos/BJZR/snesforge/releases/latest";
  var RELEASES_URL = "https://github.com/BJZR/snesforge/releases";
  var CACHE_KEY = "snesforge.release.v1";
  var CACHE_TTL_MS = 5 * 60 * 1000;
  var FETCH_TIMEOUT_MS = 10000;

  var GROUPS = [
    { id: "linux", label: "Linux", note: "AppImage or portable tarball. x86_64." },
    { id: "windows", label: "Windows", note: "Self-contained executable or portable zip. x86_64." },
    { id: "macos", label: "macOS", note: "Application bundle in a disk image." },
    { id: "android", label: "Android", note: "APK. Enable installs from your file manager when prompted." },
    { id: "web", label: "WebAssembly", note: "Browser build. Serve it over http instead of opening the file directly." },
    { id: "other", label: "Other files", note: "Additional release assets." }
  ];

  var KIND_ORDER = ["AppImage", "Windows executable", "macOS disk image", "Android package", "Portable tarball", "Portable zip", "WebAssembly build", "Asset"];

  function $(selector, root) {
    return (root || document).querySelector(selector);
  }

  function setText(el, text) {
    if (el) el.textContent = text;
  }

  function setHidden(el, hidden) {
    if (el) el.hidden = hidden;
  }

  /* ---------- platform detection ---------- */

  function detectPlatform() {
    var ua = navigator.userAgent || "";
    var platform = navigator.platform || "";
    var uaPlatform = navigator.userAgentData && navigator.userAgentData.platform
      ? navigator.userAgentData.platform
      : platform;

    if (/android/i.test(ua)) return "android";
    if (/iphone|ipad|ipod/i.test(ua)) return "ios";
    if (/windows|win32|win64/i.test(uaPlatform) || /windows/i.test(ua)) return "windows";
    if (/mac/i.test(uaPlatform) || /mac os x/i.test(ua)) return "macos";
    if (/linux|x11/i.test(uaPlatform) || /linux/i.test(ua)) return "linux";
    return "unknown";
  }

  /* ---------- release data ---------- */

  function readCache() {
    try {
      var raw = window.sessionStorage.getItem(CACHE_KEY);
      if (!raw) return null;
      var parsed = JSON.parse(raw);
      if (!parsed || !parsed.release || typeof parsed.savedAt !== "number") return null;
      return parsed;
    } catch (err) {
      return null;
    }
  }

  function writeCache(release) {
    try {
      window.sessionStorage.setItem(CACHE_KEY, JSON.stringify({
        savedAt: Date.now(),
        release: release
      }));
    } catch (err) {
      /* storage can be unavailable on file:// or in private modes */
    }
  }

  function normalizeRelease(raw) {
    if (!raw || typeof raw !== "object") return null;
    var assets = Array.isArray(raw.assets) ? raw.assets : [];
    return {
      tag: typeof raw.tag_name === "string" ? raw.tag_name : "",
      name: typeof raw.name === "string" ? raw.name : "",
      publishedAt: typeof raw.published_at === "string" ? raw.published_at : "",
      htmlUrl: typeof raw.html_url === "string" ? raw.html_url : RELEASES_URL,
      assets: assets
        .filter(function (asset) {
          return asset && typeof asset.name === "string" && typeof asset.browser_download_url === "string";
        })
        .map(function (asset) {
          return {
            name: asset.name,
            size: typeof asset.size === "number" ? asset.size : 0,
            downloads: typeof asset.download_count === "number" ? asset.download_count : 0,
            url: asset.browser_download_url
          };
        })
    };
  }

  function httpError(status, reset) {
    var err = new Error("GitHub API returned HTTP " + status);
    err.status = status;
    err.reset = reset;
    return err;
  }

  function fetchJson(url) {
    var controller = new AbortController();
    var timer = window.setTimeout(function () { controller.abort(); }, FETCH_TIMEOUT_MS);

    return fetch(url, {
      headers: { Accept: "application/vnd.github+json" },
      cache: "no-store",
      signal: controller.signal
    }).then(function (response) {
      if (!response.ok) {
        throw httpError(response.status, response.headers.get("x-ratelimit-reset"));
      }
      return response.json();
    }).finally(function () {
      window.clearTimeout(timer);
    });
  }

  function fetchText(url) {
    var controller = new AbortController();
    var timer = window.setTimeout(function () { controller.abort(); }, FETCH_TIMEOUT_MS);

    return fetch(url, { cache: "no-store", signal: controller.signal }).then(function (response) {
      if (!response.ok) throw httpError(response.status, null);
      return response.text();
    }).finally(function () {
      window.clearTimeout(timer);
    });
  }

  /* ---------- asset classification ---------- */

  function classify(asset) {
    var name = asset.name;

    if (/^source code\b/i.test(name)) return null;
    if (/sha256sums|\.sha256$|checksums?/i.test(name)) return { kind: "checksum" };

    var isWeb = /(^|[-_.])(web|wasm)([-_.]|$)/i.test(name);

    if (/\.appimage$/i.test(name)) {
      return { os: "linux", kind: "AppImage" };
    }
    if (/\.tar\.gz$/i.test(name)) {
      return isWeb
        ? { os: "web", kind: "WebAssembly build" }
        : { os: "linux", kind: "Portable tarball" };
    }
    if (/\.exe$/i.test(name)) {
      return { os: "windows", kind: "Windows executable" };
    }
    if (/\.msi$/i.test(name)) {
      return { os: "windows", kind: "Windows installer" };
    }
    if (/\.zip$/i.test(name)) {
      if (isWeb) return { os: "web", kind: "WebAssembly build" };
      return { os: "windows", kind: "Portable zip" };
    }
    if (/\.dmg$/i.test(name)) {
      return { os: "macos", kind: "macOS disk image" };
    }
    if (/\.apk$/i.test(name)) {
      return { os: "android", kind: "Android package" };
    }
    if (/\.wasm$/i.test(name) || /\.js$/i.test(name)) {
      return { os: "web", kind: "WebAssembly build" };
    }
    return { os: "other", kind: "Asset" };
  }

  function macArch(name) {
    if (/aarch64|arm64/i.test(name)) return "Apple silicon";
    if (/x86_64|x64|amd64|intel/i.test(name)) return "Intel";
    return "";
  }

  function describeAsset(asset, kind) {
    var parts = [];
    var size = formatBytes(asset.size);
    if (size) parts.push(size);
    if (kind === "macOS disk image") {
      var arch = macArch(asset.name);
      if (arch) parts.push(arch);
    }
    if (asset.downloads > 0) {
      parts.push(formatCount(asset.downloads) + (asset.downloads === 1 ? " download" : " downloads"));
    }
    return parts.join(" \u00b7 ");
  }

  /* ---------- formatting ---------- */

  function formatBytes(bytes) {
    if (typeof bytes !== "number" || !isFinite(bytes) || bytes <= 0) return "";
    var units = ["B", "KB", "MB", "GB"];
    var value = bytes;
    var unit = 0;
    while (value >= 1024 && unit < units.length - 1) {
      value /= 1024;
      unit += 1;
    }
    var digits = unit === 0 || value >= 10 ? 0 : 1;
    return value.toFixed(digits) + " " + units[unit];
  }

  function formatCount(value) {
    try {
      return new Intl.NumberFormat().format(value);
    } catch (err) {
      return String(value);
    }
  }

  function formatDate(value) {
    if (!value) return "";
    var date = new Date(value);
    if (isNaN(date.getTime())) return "";
    try {
      return date.toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
    } catch (err) {
      return date.toISOString().slice(0, 10);
    }
  }

  /* ---------- checksums ---------- */

  function parseChecksums(text) {
    var map = {};
    text.split(/\r?\n/).forEach(function (line) {
      var match = /^([a-fA-F0-9]{64})\s+\*?(.+?)\s*$/.exec(line.trim());
      if (match) map[match[2]] = match[1].toLowerCase();
    });
    return map;
  }

  function copyText(text) {
    if (navigator.clipboard && window.isSecureContext) {
      return navigator.clipboard.writeText(text);
    }
    return new Promise(function (resolve, reject) {
      var area = document.createElement("textarea");
      area.value = text;
      area.setAttribute("readonly", "");
      area.style.position = "fixed";
      area.style.top = "-1000px";
      area.style.opacity = "0";
      document.body.appendChild(area);
      area.select();
      var ok = false;
      try {
        ok = document.execCommand("copy");
      } catch (err) {
        ok = false;
      }
      document.body.removeChild(area);
      if (ok) resolve();
      else reject(new Error("Copy is not available in this browser"));
    });
  }

  function checksumButton(hash, filename) {
    var button = document.createElement("button");
    button.type = "button";
    button.className = "checksum-btn";
    button.setAttribute("aria-label", "Copy SHA-256 checksum for " + filename);

    var label = document.createElement("span");
    label.className = "sum-text";
    label.textContent = "SHA-256 " + hash.slice(0, 12) + "\u2026";

    button.appendChild(label);

    button.addEventListener("click", function () {
      copyText(hash).then(function () {
        button.classList.add("is-copied");
        label.textContent = "Copied";
        button.setAttribute("aria-label", "Checksum copied for " + filename);
        window.setTimeout(function () {
          button.classList.remove("is-copied");
          label.textContent = "SHA-256 " + hash.slice(0, 12) + "\u2026";
          button.setAttribute("aria-label", "Copy SHA-256 checksum for " + filename);
        }, 2200);
      }).catch(function () {
        label.textContent = "Copy failed";
        window.setTimeout(function () {
          label.textContent = "SHA-256 " + hash.slice(0, 12) + "\u2026";
        }, 2200);
      });
    });

    return button;
  }

  /* ---------- rendering ---------- */

  function el(tag, className, text) {
    var node = document.createElement(tag);
    if (className) node.className = className;
    if (typeof text === "string") node.textContent = text;
    return node;
  }

  function buildAsset(asset, kind, sums) {
    var item = el("li", "asset");

    var main = el("div", "asset-main");
    var kindLine = el("span", "asset-kind", kind);
    var meta = el("span", "asset-meta", describeAsset(asset, kind));
    var name = el("span", "asset-name", asset.name);
    name.title = asset.name;
    main.appendChild(kindLine);
    if (meta.textContent) main.appendChild(meta);
    main.appendChild(name);
    item.appendChild(main);

    var actions = el("div", "asset-actions");
    var hash = sums && sums[asset.name];
    if (hash) actions.appendChild(checksumButton(hash, asset.name));

    var link = el("a", "btn btn-sm", "Download");
    link.href = asset.url;
    link.rel = "noopener";
    link.setAttribute("aria-label", "Download " + asset.name + " (" + formatBytes(asset.size) + ")");
    actions.appendChild(link);

    item.appendChild(actions);
    return item;
  }

  function groupAssets(assets, sums) {
    var groups = {};

    assets.forEach(function (asset) {
      var info = classify(asset);
      if (!info || info.kind === "checksum") return;

      if (!groups[info.os]) groups[info.os] = [];
      groups[info.os].push({ asset: asset, kind: info.kind });
    });

    GROUPS.forEach(function (definition) {
      var list = groups[definition.id];
      if (!list || list.length === 0) return;

      list.sort(function (a, b) {
        var ai = KIND_ORDER.indexOf(a.kind);
        var bi = KIND_ORDER.indexOf(b.kind);
        if (ai !== bi) return ai - bi;
        return a.asset.name.localeCompare(b.asset.name);
      });
    });

    return groups;
  }

  function buildGroup(definition, entries, sums, targetPlatform) {
    var section = el("section", "download-group");
    section.dataset.os = definition.id;
    if (definition.id === targetPlatform) {
      section.classList.add("is-target");
      section.setAttribute("aria-label", definition.label + " (matches your platform)");
    } else {
      section.setAttribute("aria-label", definition.label);
    }

    var head = el("div", "group-head");
    head.appendChild(el("h3", null, definition.label));

    var isPreview = definition.id === "android" || definition.id === "web";
    var badge = null;
    if (definition.id === targetPlatform) {
      badge = el("span", "badge badge-target", "Your platform");
      head.appendChild(badge);
    } else if (isPreview) {
      head.appendChild(el("span", "badge badge-preview", "Preview"));
    }
    section.appendChild(head);

    section.appendChild(el("p", "muted small", definition.note));

    var list = el("ul", "asset-list");
    entries.forEach(function (entry) {
      list.appendChild(buildAsset(entry.asset, entry.kind, sums));
    });
    section.appendChild(list);

    return section;
  }

  function updateVersionDisplay(release) {
    var versionNodes = document.querySelectorAll("[data-release-version]");
    var dateNodes = document.querySelectorAll("[data-release-date]");

    var versionText = release && release.tag ? release.tag : "unavailable";
    var dateText = release && release.publishedAt
      ? "published " + formatDate(release.publishedAt)
      : "release data unavailable";

    Array.prototype.forEach.call(versionNodes, function (node) { node.textContent = versionText; });
    Array.prototype.forEach.call(dateNodes, function (node) { node.textContent = dateText; });
  }

  function showFallback(message, isError) {
    var status = $("#release-status");
    setText(status, isError ? message : "");
    setHidden(status, !isError);

    var fallback = $("#download-fallback");
    var reason = $("#fallback-reason");
    setText(reason, message || "The GitHub API did not respond.");
    setHidden(fallback, false);
    setHidden($("#downloads"), true);
  }

  function renderRelease(release, sums, sourceNote) {
    var assets = release.assets || [];
    var groups = groupAssets(assets, sums);
    var platforms = Object.keys(groups);

    if (platforms.length === 0) {
      showFallback("The latest release (" + release.tag + ") does not contain downloadable assets yet. Use the releases page to check for updates.", true);
      return;
    }

    var target = detectPlatform();
    var container = $("#downloads");
    container.textContent = "";

    var ordered = GROUPS.filter(function (definition) {
      return groups[definition.id] && groups[definition.id].length > 0;
    });

    if (target !== "unknown") {
      ordered.sort(function (a, b) {
        var at = a.id === target ? 0 : 1;
        var bt = b.id === target ? 0 : 1;
        return at - bt;
      });
    }

    ordered.forEach(function (definition) {
      container.appendChild(buildGroup(definition, groups[definition.id], sums, target));
    });

    setHidden(container, false);
    setHidden($("#download-fallback"), true);

    var status = $("#release-status");
    var assetCount = assets.filter(function (asset) {
      var info = classify(asset);
      return info && info.kind !== "checksum";
    }).length;

    var summary = "Latest release " + (release.tag || "") + " \u00b7 " + assetCount +
      (assetCount === 1 ? " asset" : " assets");
    if (release.publishedAt) summary += " \u00b7 " + formatDate(release.publishedAt);
    if (sourceNote) summary += " \u00b7 " + sourceNote;
    setText(status, summary);
    status.classList.remove("is-error");

    updateVersionDisplay(release);
  }

  function describeFailure(err) {
    if (!err) return { message: "The GitHub API did not respond.", error: true };
    if (err.name === "AbortError") {
      return { message: "The request to the GitHub API timed out. Check your connection and reload.", error: true };
    }
    if (err.status === 403 || err.status === 429) {
      var reset = err.reset ? Number(err.reset) : 0;
      var when = reset ? new Date(reset * 1000) : null;
      var time = when && !isNaN(when.getTime())
        ? when.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })
        : "later";
      return {
        message: "The GitHub API rate limit was reached. The limit resets at " + time +
          ". You can download directly from the releases page in the meantime.",
        error: true
      };
    }
    if (err.status === 404) {
      return { message: "No published release was found yet. Build from source or watch the repository for the first release.", error: true };
    }
    if (err.status) {
      return { message: "GitHub returned HTTP " + err.status + ". Try the releases page directly.", error: true };
    }
    return { message: "The release list could not be loaded. You may be offline; the releases page still works.", error: true };
  }

  function loadRelease() {
    var container = $("#downloads");
    var status = $("#release-status");
    if (!container || !status) return;

    var cached = readCache();
    var now = Date.now();
    var fresh = cached && now - cached.savedAt < CACHE_TTL_MS;

    if (fresh) {
      var cachedRelease = normalizeRelease(cached.release);
      if (cachedRelease) {
        withChecksums(cachedRelease).then(function (sums) {
          renderRelease(cachedRelease, sums, "cached");
        });
        return;
      }
    }

    fetchJson(API_URL).then(function (raw) {
      var release = normalizeRelease(raw);
      if (!release) throw new Error("Unexpected release payload");
      writeCache(release);
      return withChecksums(release).then(function (sums) {
        renderRelease(release, sums, "");
      });
    }).catch(function (err) {
      var stale = readCache();
      var staleRelease = stale ? normalizeRelease(stale.release) : null;

      if (staleRelease) {
        withChecksums(staleRelease).then(function (sums) {
          renderRelease(staleRelease, sums, "cached copy, API unavailable");
        });
        return;
      }

      var failure = describeFailure(err);
      updateVersionDisplay(null);
      showFallback(failure.message, true);
    });
  }

  function withChecksums(release) {
    var checksumAsset = release.assets.filter(function (asset) {
      return /sha256sums|checksums?\.(txt|sha256)$/i.test(asset.name) ||
        /^SHA256SUMS/i.test(asset.name);
    })[0];

    if (!checksumAsset) return Promise.resolve(null);

    return fetchText(checksumAsset.url).then(function (text) {
      var sums = parseChecksums(text);
      return Object.keys(sums).length > 0 ? sums : null;
    }).catch(function () {
      return null;
    });
  }

  /* ---------- mobile navigation ---------- */

  function initNav() {
    var toggle = $(".nav-toggle");
    var nav = $("#site-nav");
    if (!toggle || !nav) return;

    var media = window.matchMedia("(min-width: 761px)");

    function setOpen(open) {
      nav.classList.toggle("is-open", open);
      toggle.setAttribute("aria-expanded", open ? "true" : "false");
      document.body.classList.toggle("mobile-nav-open", open && !media.matches);
      var label = toggle.querySelector(".sr-only");
      setText(label, open ? "Close menu" : "Open menu");
    }

    toggle.addEventListener("click", function () {
      setOpen(!nav.classList.contains("is-open"));
    });

    Array.prototype.forEach.call(nav.querySelectorAll("a"), function (link) {
      link.addEventListener("click", function () { setOpen(false); });
    });

    document.addEventListener("click", function (event) {
      if (!nav.classList.contains("is-open")) return;
      if (nav.contains(event.target) || toggle.contains(event.target)) return;
      setOpen(false);
    });

    document.addEventListener("keydown", function (event) {
      if (event.key === "Escape" && nav.classList.contains("is-open")) {
        setOpen(false);
        toggle.focus();
      }
    });

    function onBreakpoint() {
      if (media.matches) setOpen(false);
    }

    if (typeof media.addEventListener === "function") {
      media.addEventListener("change", onBreakpoint);
    } else if (typeof media.addListener === "function") {
      media.addListener(onBreakpoint);
    }
  }

  /* ---------- boot ---------- */

  document.documentElement.classList.add("js");

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", function () {
      initNav();
      loadRelease();
    });
  } else {
    initNav();
    loadRelease();
  }
})();
