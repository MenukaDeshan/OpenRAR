(function () {
  const root = document.documentElement;
  const themeToggle = document.getElementById("themeToggle");
  const savedTheme = localStorage.getItem("openrar-theme");
  if (savedTheme === "dark" || savedTheme === "light") {
    root.setAttribute("data-theme", savedTheme);
  }

  themeToggle.addEventListener("click", () => {
    const next = root.getAttribute("data-theme") === "dark" ? "light" : "dark";
    root.setAttribute("data-theme", next);
    localStorage.setItem("openrar-theme", next);
  });

  const stageTabs = document.querySelectorAll("[data-stage-view]");
  const explorerView = document.getElementById("winExplorerView");
  const contextView = document.getElementById("winContextView");
  const stageHint = document.getElementById("stageHint");

  stageTabs.forEach((tab) => {
    tab.addEventListener("click", () => {
      const target = tab.getAttribute("data-stage-view");
      stageTabs.forEach((t) => {
        const active = t === tab;
        t.classList.toggle("is-active", active);
        t.setAttribute("aria-selected", String(active));
      });
      explorerView.classList.toggle("is-hidden", target !== "explorer");
      contextView.classList.toggle("is-hidden", target !== "context");
      stageHint.textContent =
        target === "explorer"
          ? "Click any archive row to inspect inside"
          : "Top-level menu sits directly above Show more options";
    });
  });

  const views = {
    downloads: {
      path: "C:\\Users\\Deshan\\Downloads",
      parent: null,
      items: [
        { name: "release-v0.3.0-assets.rar", type: "RAR5 Archive", size: "48.2 MB", packed: "31.6 MB", dot: "dot-rar", open: "rar_inner" },
        { name: "OpenRAR-src-0.3.0.zip", type: "ZIP Archive", size: "14.8 MB", packed: "6.4 MB", dot: "dot-zip", open: "zip_inner" },
        { name: "workspace-backup.7z", type: "7Z Archive", size: "112.0 MB", packed: "38.9 MB", dot: "dot-7z", open: "sevenz_inner" },
        { name: "Releases", type: "File folder", size: "—", packed: "—", dot: "dot-dir", open: "releases" }
      ]
    },
    releases: {
      path: "C:\\Users\\Deshan\\Releases",
      parent: "downloads",
      items: [
        { name: "OpenRAR-x64-0.3.0-Setup.exe", type: "Application", size: "12.45 MB", packed: "—", dot: "dot-dir" },
        { name: "SHA256SUMS.txt", type: "Text Document", size: "95 B", packed: "—", dot: "dot-dir" },
        { name: "latest.json", type: "JSON File", size: "313 B", packed: "—", dot: "dot-dir" }
      ]
    },
    rar_inner: {
      path: "C:\\Users\\Deshan\\Downloads\\release-v0.3.0-assets.rar",
      parent: "downloads",
      items: [
        { name: "openrar-logo.svg", type: "SVG Graphic", size: "7.8 KB", packed: "3.1 KB", dot: "dot-dir" },
        { name: "openrar-logo.png", type: "PNG Image", size: "396 KB", packed: "384 KB", dot: "dot-dir" },
        { name: "openrar.ico", type: "Icon Resource", size: "77.5 KB", packed: "51.2 KB", dot: "dot-dir" },
        { name: "AppxManifest.xml", type: "XML Manifest", size: "3.0 KB", packed: "1.1 KB", dot: "dot-dir" }
      ]
    },
    zip_inner: {
      path: "C:\\Users\\Deshan\\Downloads\\OpenRAR-src-0.3.0.zip",
      parent: "downloads",
      items: [
        { name: "src\\archive.rs", type: "Rust Source", size: "58.4 KB", packed: "14.2 KB", dot: "dot-dir" },
        { name: "src\\ui.rs", type: "Rust Source", size: "173.7 KB", packed: "36.8 KB", dot: "dot-dir" },
        { name: "crates\\openrar-ext\\src\\lib.rs", type: "Rust Source", size: "14.0 KB", packed: "4.3 KB", dot: "dot-dir" },
        { name: "Cargo.toml", type: "TOML Manifest", size: "1.4 KB", packed: "0.6 KB", dot: "dot-dir" }
      ]
    },
    sevenz_inner: {
      path: "C:\\Users\\Deshan\\Downloads\\workspace-backup.7z",
      parent: "downloads",
      items: [
        { name: "openrar.exe", type: "Application", size: "10.2 MB", packed: "3.8 MB", dot: "dot-dir" },
        { name: "openrar-cli.exe", type: "Application", size: "2.1 MB", packed: "0.9 MB", dot: "dot-dir" },
        { name: "openrar_ext.dll", type: "Shell Extension", size: "255.5 KB", packed: "96.4 KB", dot: "dot-dir" }
      ]
    }
  };

  let currentKey = "downloads";
  let selectedIndex = 0;

  const fileRowsEl = document.getElementById("fileRows");
  const breadcrumbEl = document.getElementById("breadcrumb");
  const winTitleEl = document.getElementById("winTitleText");
  const statusLeftEl = document.getElementById("statusLeft");
  const statusRightEl = document.getElementById("statusRight");
  const btnUpDir = document.getElementById("btnUpDir");
  const sideBtns = document.querySelectorAll(".side-item[data-folder]");

  function renderExplorer(key, message) {
    currentKey = key;
    const view = views[key];
    selectedIndex = 0;
    breadcrumbEl.textContent = view.path;
    winTitleEl.textContent = "OpenRAR — " + view.path;
    fileRowsEl.innerHTML = "";

    view.items.forEach((item, idx) => {
      const tr = document.createElement("tr");
      if (idx === selectedIndex) tr.classList.add("is-selected");
      tr.innerHTML =
        '<td><span class="file-cell"><span class="dot ' +
        item.dot +
        '"></span><span>' +
        item.name +
        "</span></span></td>" +
        "<td>" +
        item.type +
        "</td>" +
        '<td class="num">' +
        item.size +
        "</td>" +
        '<td class="num">' +
        item.packed +
        "</td>";

      tr.addEventListener("click", () => {
        selectedIndex = idx;
        fileRowsEl.querySelectorAll("tr").forEach((r, i) => r.classList.toggle("is-selected", i === idx));
        if (item.open) {
          renderExplorer(item.open, "Opened " + item.name);
        } else {
          statusLeftEl.textContent = "Selected " + item.name + " (" + item.size + ")";
        }
      });

      fileRowsEl.appendChild(tr);
    });

    sideBtns.forEach((btn) => {
      const folder = btn.getAttribute("data-folder");
      btn.classList.toggle("is-selected", folder === key || (folder === "downloads" && key !== "releases"));
    });

    statusLeftEl.textContent = message || view.items.length + " items · Ready";
  }

  sideBtns.forEach((btn) => {
    btn.addEventListener("click", () => renderExplorer(btn.getAttribute("data-folder")));
  });

  btnUpDir.addEventListener("click", () => {
    const parent = views[currentKey].parent;
    if (parent) renderExplorer(parent, "Returned to " + views[parent].path);
  });

  const actionMessages = {
    add: "Create archive dialog: ZIP, 7Z, TAR.GZ, or TAR",
    extract: "Extract ready: Zip-Slip path traversal guard verified",
    test: "Integrity check passed: 0 corrupted entries",
    view: "Quick preview ready for text, JSON, XML, and source files",
    info: "SHA-256 checksum verified in Info panel",
    repair: "ZIP header scan complete: archive structure healthy"
  };

  document.querySelectorAll(".tb-btn[data-action]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const act = btn.getAttribute("data-action");
      const item = views[currentKey].items[selectedIndex];
      statusLeftEl.textContent = actionMessages[act];
      statusRightEl.textContent = item ? item.name : "Ready";
    });
  });

  renderExplorer("downloads");

  const cliSnippets = {
    list: "openrar-cli list release-v0.3.0-assets.rar\n\n# With password-protected archives:\nopenrar-cli list secret.7z -p <password>",
    extract: "openrar-cli extract release-v0.3.0-assets.rar .\\output\n\n# Skip existing files without overwriting:\nopenrar-cli extract archive.zip .\\output --no-overwrite",
    create: "openrar-cli create backup.zip .\\src .\\README.md --level best\n\n# Supported outputs: .zip, .7z, .tar.gz, .tar",
    test: "openrar-cli test workspace-backup.7z\n\n# Exits with code 0 when every entry passes verification"
  };

  const cliCodeEl = document.getElementById("cliCode");
  const cliPills = document.querySelectorAll(".cli-pill[data-cmd]");
  let activeCmd = "list";

  function setCliCmd(cmd) {
    activeCmd = cmd;
    cliCodeEl.textContent = cliSnippets[cmd];
    cliPills.forEach((p) => p.classList.toggle("is-active", p.getAttribute("data-cmd") === cmd));
  }

  cliPills.forEach((p) => p.addEventListener("click", () => setCliCmd(p.getAttribute("data-cmd"))));
  setCliCmd("list");

  function copyWithFeedback(button, text) {
    const original = button.textContent;
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(() => {
        button.textContent = "Copied";
        setTimeout(() => {
          button.textContent = original;
        }, 1600);
      });
    }
  }

  document.getElementById("copyCliBtn").addEventListener("click", function () {
    copyWithFeedback(this, cliSnippets[activeCmd]);
  });

  document.getElementById("copyShaBtn").addEventListener("click", function () {
    const sha = document.getElementById("shaValue").textContent.trim();
    copyWithFeedback(this, sha);
  });
})();
