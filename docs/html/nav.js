// Builds the site navigation, the "On this page" list and the previous/next
// links on every page, so the list of pages lives in one place.
(function () {
  var SECTIONS = [
    ["Start here", [
      ["index.html", "Overview"],
      ["architecture.html", "Architecture"],
      ["development.html", "Building and testing"],
      ["performance.html", "Performance"]
    ]],
    ["Using NyX", [
      ["windows-tabs-panes.html", "Windows, tabs and panes"],
      ["sessions.html", "Sessions and closing"],
      ["sidebar.html", "Sidebar"],
      ["status-bar.html", "Status bar"],
      ["history.html", "History and the prompt"],
      ["finder.html", "Finder and search"],
      ["paths.html", "Paths and links"],
      ["editor.html", "Editor"],
      ["preview.html", "Preview"],
      ["git.html", "Git panel"],
      ["browser.html", "Browser"],
      ["web-automation.html", "Pages an agent drives"],
      ["voice.html", "Voice typing"],
      ["pilot.html", "Pilot"]
    ]],
    ["Reference", [
      ["configuration.html", "Configuration"],
      ["command-line.html", "Command line"],
      ["shortcuts.html", "Shortcuts and menus"],
      ["skills.html", "Agent skills"]
    ]],
    ["Internals", [
      ["engine.html", "Terminal engine (nyx-vt)"],
      ["pty.html", "Shell I/O (nyx-pty)"],
      ["images.html", "Images (nyx-images)"],
      ["rendering.html", "Renderer"],
      ["chrome-ui.html", "Chrome and app loop"],
      ["editor-internals.html", "Editor engine (nyx-edit)"],
      ["git-engine.html", "Git engine (nyx-git)"],
      ["git-internals.html", "Git panel internals"],
      ["browser-internals.html", "Browser internals"],
      ["sight.html", "Chrome panes (nyx-sight)"],
      ["voice-internals.html", "Voice engine (nyx-voice)"]
    ]]
  ];

  var here = location.pathname.split("/").pop() || "index.html";
  var flat = [];
  var nav = document.createElement("nav");
  nav.id = "site-nav";
  var html = '<a class="brand" href="index.html">NyX<small>Documentation</small></a>';
  SECTIONS.forEach(function (s) {
    html += "<h4>" + s[0] + "</h4>";
    s[1].forEach(function (p) {
      flat.push(p);
      html += '<a class="page' + (p[0] === here ? " current" : "") + '" href="' + p[0] + '">' + p[1] + "</a>";
    });
  });
  nav.innerHTML = html;
  document.body.insertBefore(nav, document.body.firstChild);

  var main = document.querySelector("main");
  if (!main) return;

  // Contents of this page, from its h2 and h3 headings.
  var heads = main.querySelectorAll("h2, h3");
  if (heads.length > 1) {
    var toc = document.createElement("aside");
    toc.id = "page-toc";
    var t = "<h4>On this page</h4>";
    var used = {};
    heads.forEach(function (h) {
      if (!h.id) {
        var id = h.textContent.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "section";
        var n = id, i = 2;
        while (used[n] || document.getElementById(n)) n = id + "-" + i++;
        h.id = n;
      }
      used[h.id] = true;
      t += '<a class="' + h.tagName.toLowerCase() + '" href="#' + h.id + '">' + h.textContent + "</a>";
    });
    toc.innerHTML = t;
    document.body.appendChild(toc);
  }

  // Previous and next page.
  var at = -1;
  flat.forEach(function (p, i) { if (p[0] === here) at = i; });
  if (at >= 0) {
    var pager = document.createElement("div");
    pager.className = "pager";
    var prev = flat[at - 1], next = flat[at + 1];
    pager.innerHTML =
      (prev ? '<a href="' + prev[0] + '">&larr; ' + prev[1] + "</a>" : "<span></span>") +
      (next ? '<a href="' + next[0] + '">' + next[1] + " &rarr;</a>" : "<span></span>");
    main.appendChild(pager);
  }
})();
