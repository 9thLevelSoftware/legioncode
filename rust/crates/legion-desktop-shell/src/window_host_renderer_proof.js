(() => {
  if (window !== window.top) return;
  const boardSelector = '[title="Workflow board for Realignment proof"], [aria-label="Workflow board for Realignment proof"]';
  const originalDesign = "Ledger reconciliation design — saved clarification";
  const revisedDesign = "Ledger reconciliation design — verified desktop draft";
  const signal = (phase) => window.ipc.postMessage(JSON.stringify({method: "test.nativeRenderer.phase", phase}));
  let previousDiagnostic = "";
  let diagnosticCount = 0;
  const diagnostic = () => {
    const value = JSON.stringify({method: "test.nativeRenderer.diagnostic", scriptStarted: true,
      domReady: document.readyState !== "loading", desktopBridgePresent: !!window.desktopBridge,
      rootMounted: !!document.getElementById("root")?.childElementCount,
      sidebarBoardPresent: !!document.querySelector(boardSelector),
      boardTabPresent: !!document.getElementById("workflow-board-tab-product")});
    if (diagnosticCount < 8 && value !== previousDiagnostic) {
      previousDiagnostic = value;
      diagnosticCount++;
      window.ipc.postMessage(value);
    }
  };
  diagnostic();
  document.addEventListener("DOMContentLoaded", diagnostic, {once: true});
  const visible = (element) => element && element.getClientRects().length > 0;
  const boardRoute = () => location.hash.slice(1).split("?", 2);
  const wait = (predicate) => new Promise((resolve) => {
    const find = () => {
      diagnostic();
      const value = predicate();
      if (!value) return;
      observer.disconnect();
      document.removeEventListener("DOMContentLoaded", find);
      resolve(value);
    };
    const observer = new MutationObserver(find);
    observer.observe(document, {childList: true, subtree: true, attributes: true, characterData: true});
    document.addEventListener("DOMContentLoaded", find, {once: true});
    find();
  });
  const selectedPanel = (name) => {
    const tab = document.getElementById(`workflow-board-tab-${name}`);
    const panel = document.getElementById(`workflow-board-tabpanel-${name}`);
    return tab?.getAttribute("aria-selected") === "true" && visible(panel) ? panel : null;
  };
  const navigate = async (name, text) => {
    const tab = await wait(() => {
      const element = document.getElementById(`workflow-board-tab-${name}`);
      return visible(element) && !element.disabled ? element : null;
    });
    tab.click();
    await wait(() => {
      const panel = selectedPanel(name);
      if (!panel) return false;
      if (name === "product") {
        return Array.from(panel.querySelectorAll("label")).some((label) =>
          label.textContent.trim() === "Product name" && label.control?.value === "Ledger accuracy");
      }
      return panel.textContent.includes(text);
    });
  };
  const designButton = (label) => Array.from(selectedPanel("design")?.querySelectorAll("button") ?? [])
    .find((button) => button.textContent.trim() === label && visible(button) && !button.disabled);
  const designTitle = () => Array.from(selectedPanel("design")?.querySelectorAll("label") ?? [])
    .find((label) => label.textContent.trim() === "Design title")?.control;
  void (async () => {
    await wait(() => document.readyState !== "loading" && window.desktopBridge
      && document.getElementById("root")?.childElementCount);
    signal("mainRendererReady");
    window.ipc.postMessage(JSON.stringify({method: "test.nativeRenderer.navigate"}));
    await wait(() => {
      const [path, search] = boardRoute();
      return path.endsWith("/board")
        && new URLSearchParams(search).get("projectId") === "99794e95-ba14-4a64-97bf-17530cd89a91"
        && visible(document.getElementById("workflow-board-tab-product"));
    });
    signal("board");
    await navigate("product", "Ledger accuracy");
    signal("product");
    await navigate("design", originalDesign);
    signal("design");
    const revise = await wait(() => designButton("Revise design"));
    revise.click();
    const title = await wait(() => {
      const input = designTitle();
      return input instanceof HTMLInputElement && input.value === originalDesign ? input : null;
    });
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
    title.focus();
    setValue.call(title, revisedDesign);
    title.dispatchEvent(new Event("input", {bubbles: true}));
    const save = await wait(() => designButton("Save design draft"));
    signal("designSaveRequested");
    save.click();
    await wait(() => {
      const panel = selectedPanel("design");
      return panel && !designTitle() && panel.textContent.includes(revisedDesign);
    });
    signal("designSaved");
    await navigate("overview", "Confirm reconciliation totals");
    signal("overviewCard");
    await navigate("design", revisedDesign);
    signal("designReopened");
  })().catch(() => signal("scriptFailure"));
})();
