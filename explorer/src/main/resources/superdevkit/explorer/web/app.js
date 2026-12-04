(() => {
    const srcEl = document.getElementById("src");
    const gutterEl = document.getElementById("srcGutter");
    const asmEl = document.getElementById("asm");
    const statusEl = document.getElementById("status");
    const diagEl = document.getElementById("diag");
    const diagBox = document.getElementById("diagBox");
    const backendEl = document.getElementById("backend");
    const keepInlinedEl = document.getElementById("keepInlined");
    const hideDirectivesEl = document.getElementById("hideDirectives");
    const hideCommentsEl = document.getElementById("hideComments");
    const mapLinesEl = document.getElementById("mapLines");
    const compileBtn = document.getElementById("compile");

    // Current compile result; lineMap[i] is the C source line (1-based) for asm line i (0-based)
    let current = { asm: [], lineMap: [], warnings: [], errors: [], timing: "" };

    function updateGutter() {
        const n = srcEl.value.split("\n").length;
        let out = "";
        for (let i = 1; i <= n; i++) out += i + "\n";
        gutterEl.textContent = out;
    }

    function classify(line) {
        const s = line.trimStart();
        if (s.length === 0) return "";
        if (s.startsWith(";")) return "comment";
        if (s.startsWith(".")) return "directive";
        // a line that is only a label (ends with ':'): don't treat as directive
        if (/^[A-Za-z_][\w.]*:\s*$/.test(s)) return "label";
        return "";
    }

    function render() {
        const hideDir = hideDirectivesEl.checked;
        const hideCmt = hideCommentsEl.checked;
        asmEl.innerHTML = "";
        const frag = document.createDocumentFragment();
        for (let i = 0; i < current.asm.length; i++) {
            const line = current.asm[i];
            const cls = classify(line);
            const hidden = (cls === "directive" && hideDir) || (cls === "comment" && hideCmt);
            const row = document.createElement("div");
            row.className = "line" + (cls ? " " + cls : "") + (hidden ? " hidden" : "");
            row.dataset.src = current.lineMap[i] || 0;
            const num = document.createElement("span");
            num.className = "num";
            num.textContent = (i + 1);
            const text = document.createElement("span");
            text.textContent = line || " ";
            row.appendChild(num);
            row.appendChild(text);
            frag.appendChild(row);
        }
        asmEl.appendChild(frag);
        updateStatus();
    }

    function updateStatus() {
        if (current.errors.length > 0) {
            statusEl.textContent = current.errors.length + " error(s)";
            statusEl.className = "status error";
            diagBox.parentElement.classList.add("has-errors");
            diagBox.open = true;
        } else {
            const n = current.asm.filter(l => !/^\s*$|^\s*[;.]/.test(l)).length;
            statusEl.textContent = "ok · " + n + " instructions · " + current.warnings.length + " warning(s)";
            statusEl.className = "status ok";
            diagBox.parentElement.classList.remove("has-errors");
            diagBox.open = false;
        }
        const parts = [];
        if (current.errors.length) parts.push("# errors\n" + current.errors.join("\n"));
        if (current.warnings.length) parts.push("# warnings\n" + current.warnings.join("\n"));
        if (current.timing && current.timing.trim().length) parts.push("# timing\n" + current.timing);
        diagEl.textContent = parts.join("\n\n");
    }

    async function compile() {
        statusEl.textContent = "compiling...";
        statusEl.className = "status";
        try {
            const res = await fetch("/api/compile", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({
                    source: srcEl.value,
                    backend: backendEl.value,
                    keepInlined: keepInlinedEl.checked,
                    fastRom: true,
                }),
            });
            if (!res.ok) throw new Error("HTTP " + res.status);
            const data = await res.json();
            current = {
                asm: data.asm || [],
                lineMap: data.lineMap || [],
                warnings: data.warnings || [],
                errors: data.errors || [],
                timing: data.timing || "",
            };
            render();
        } catch (e) {
            current = { asm: [], lineMap: [], warnings: [], errors: ["request failed: " + e.message], timing: "" };
            render();
        }
    }

    // Line-mapping: hover an asm line, highlight the matching source line (and vice versa).
    function clearHighlights() {
        asmEl.querySelectorAll(".line.hl").forEach(r => r.classList.remove("hl"));
        srcEl.style.background = "";
    }

    function highlightSrc(lineNum) {
        if (!mapLinesEl.checked) return;
        srcEl.style.background = `linear-gradient(transparent ${(lineNum - 1) * 1.5}em, #264f78 ${(lineNum - 1) * 1.5}em, #264f78 ${lineNum * 1.5}em, transparent ${lineNum * 1.5}em)`;
        srcEl.style.backgroundSize = "100% auto";
        srcEl.style.backgroundRepeat = "no-repeat";
        srcEl.style.backgroundPosition = "0 0.5em"; // line-height 1.5, padding-top 8px ~ 0.5em
    }

    asmEl.addEventListener("mousemove", (e) => {
        const row = e.target.closest(".line");
        if (!row || !mapLinesEl.checked) return;
        const src = parseInt(row.dataset.src, 10);
        if (!src) { clearHighlights(); return; }
        asmEl.querySelectorAll(".line.hl").forEach(r => r.classList.remove("hl"));
        // highlight every asm line mapping to the same C line
        asmEl.querySelectorAll(".line").forEach(r => {
            if (parseInt(r.dataset.src, 10) === src) r.classList.add("hl");
        });
        highlightSrc(src);
    });

    asmEl.addEventListener("mouseleave", clearHighlights);

    srcEl.addEventListener("input", () => { updateGutter(); });
    srcEl.addEventListener("scroll", () => { gutterEl.style.transform = `translateY(${-srcEl.scrollTop}px)`; });
    srcEl.addEventListener("keydown", (e) => {
        if (e.key === "Tab") {
            e.preventDefault();
            const s = srcEl.selectionStart, end = srcEl.selectionEnd;
            srcEl.value = srcEl.value.slice(0, s) + "    " + srcEl.value.slice(end);
            srcEl.selectionStart = srcEl.selectionEnd = s + 4;
            updateGutter();
        }
        if ((e.ctrlKey || e.metaKey) && e.key === "Enter") { e.preventDefault(); compile(); }
    });

    compileBtn.addEventListener("click", compile);
    [hideDirectivesEl, hideCommentsEl].forEach(el => el.addEventListener("change", render));
    [backendEl, keepInlinedEl].forEach(el => el.addEventListener("change", compile));

    updateGutter();
    compile();
})();
