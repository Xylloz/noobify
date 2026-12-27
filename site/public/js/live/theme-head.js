// Runs first, in the head, before anything is painted: the theme picked on an earlier
// visit (kept in this browser only, never sent anywhere), so the page never flashes
// Midnight before it. Nothing picked, or no script: Midnight, the page's own.
// (The list is relay/src/brand.js's; site/test-brand.mjs checks they agree.)
(function () {
  var root = document.documentElement;
  root.classList.add("js");
  var themes = ["midnight", "dusk", "ember", "sakura", "moss", "nord", "light"];
  var bg = {
    midnight: "#000000",
    dusk: "#0d0e18",
    ember: "#0f0a08",
    sakura: "#130c10",
    moss: "#0a0e0b",
    nord: "#181c24",
    light: "#f0ece4"
  };
  try {
    var picked = localStorage.getItem("noobify-theme");
    if (picked && themes.indexOf(picked) >= 0) {
      root.setAttribute("data-theme", picked);
      var scheme = document.querySelector('meta[name="color-scheme"]');
      if (scheme) scheme.setAttribute("content", picked === "light" ? "light" : "dark");
      var tc = document.querySelector('meta[name="theme-color"]');
      if (tc && bg[picked]) tc.setAttribute("content", bg[picked]);
    }
  } catch (e) {
    /* storage turned off: Midnight */
  }
})();
