// Runs first, in the head, before anything is painted: the theme picked on an earlier
// visit (kept in this browser only, never sent anywhere), so the page never shows
// Midnight for a moment before it. Nothing picked, or no script: Midnight, the page's
// own. (The list is relay/src/brand.js's; site/test-brand.mjs checks they agree.)
(function () {
  var root = document.documentElement;
  root.classList.add("js");
  var themes = ["midnight", "dusk", "ember", "sakura", "moss", "nord", "skyline"];
  try {
    var picked = localStorage.getItem("noobify-theme");
    if (picked && themes.indexOf(picked) >= 0) root.setAttribute("data-theme", picked);
  } catch (e) {
    /* storage turned off: Midnight */
  }
})();
