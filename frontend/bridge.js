(() => {
  const tauri = window.__TAURI__;
  const webview = window.chrome?.webview;
  const dispatch = (name, payload) => {
    document.dispatchEvent(new CustomEvent(name, { detail: payload }));
  };
  const reportError = error => {
    const message = error instanceof Error ? error.message : String(error);
    console.error("Damage report IPC failed:", error);
    dispatch("report:state", { status: "error", message });
  };

  if (tauri?.core?.invoke && tauri?.event?.listen) {
    window.damageReportBridge = Object.freeze({
      async selectRound(roundId) {
        try {
          await tauri.core.invoke("select_round", { roundId });
        } catch (error) {
          reportError(error);
        }
      },
      async loadReplay() {
        try {
          await tauri.core.invoke("load_replay");
        } catch (error) {
          reportError(error);
        }
      },
    });

    void (async () => {
      try {
        await tauri.event.listen("report-state", event => {
          dispatch("report:state", event.payload);
        });
        await tauri.event.listen("match-report", event => {
          dispatch("report:match", event.payload);
        });
        await tauri.event.listen("round-selected", event => {
          dispatch("report:round-selected", event.payload);
        });
        await tauri.event.listen("round-updated", event => {
          dispatch("report:round-updated", event.payload);
        });

        await tauri.core.invoke("frontend_ready");
      } catch (error) {
        reportError(error);
      }
    })();
    return;
  }

  if (webview?.postMessage && webview?.addEventListener) {
    const post = payload => webview.postMessage(JSON.stringify(payload));
    window.damageReportBridge = Object.freeze({
      async selectRound(roundId) {
        post({ type: "select_round", roundId });
      },
      async loadReplay() {
        post({ type: "load_replay" });
      },
    });

    webview.addEventListener("message", event => {
      let msg;
      try {
        msg = typeof event.data === "string" ? JSON.parse(event.data) : event.data || {};
      } catch (error) {
        reportError(error);
        return;
      }
      if (msg.type === "report-state") dispatch("report:state", msg.payload);
      if (msg.type === "match-report") dispatch("report:match", msg.payload);
      if (msg.type === "round-selected") dispatch("report:round-selected", msg.payload);
      if (msg.type === "round-updated") dispatch("report:round-updated", msg.payload);
    });

    const measureAndPostSize = () => {
      const appEl = document.getElementById("app");
      if (!appEl) return;
      const header = appEl.querySelector(".report-header");
      const content = appEl.querySelector(".report-content");
      const footer = appEl.querySelector(".report-footer");
      if (!header || !content || !footer) return;
      const width = Math.ceil(appEl.getBoundingClientRect().width);
      const height = Math.ceil(
        header.getBoundingClientRect().height +
        content.scrollHeight +
        footer.getBoundingClientRect().height + 2
      );
      post({ type: "resize", width, height });
    };
    let sizeFrame = null;
    const scheduleSize = () => {
      if (sizeFrame !== null) return;
      sizeFrame = requestAnimationFrame(() => {
        sizeFrame = null;
        measureAndPostSize();
      });
    };
    const appEl = document.getElementById("app");
    if (appEl && typeof ResizeObserver !== "undefined") {
      const observer = new ResizeObserver(scheduleSize);
      observer.observe(appEl);
      window.__damageReportResizeObserver = observer;
    }
    if (appEl && typeof MutationObserver !== "undefined") {
      const observer = new MutationObserver(scheduleSize);
      observer.observe(appEl, { childList: true, subtree: true, characterData: true });
      window.__damageReportMutationObserver = observer;
    }
    window.addEventListener("resize", scheduleSize);
    window.addEventListener("load", scheduleSize);
    scheduleSize();

    post({ type: "frontend_ready" });
    return;
  }

  reportError(new Error("No supported overlay bridge is available."));
})();
