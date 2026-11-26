// The visualiser demo, for a page that loads demos one by one (as a module or a plain
// script): it starts the demos' loader, which mounts every [data-demo] the page
// wants. The demo itself is parts/visualiser.js.
import("/demos/demos.js");
