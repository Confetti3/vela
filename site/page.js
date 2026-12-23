"use strict";
/* The crew and season buttons. */
(() => {
  const { MATES, Grid, state, scenes } = Vela, by = (id) => document.getElementById(id);
  const pickOne = (list, chosen) => { for (const other of list.children) other.setAttribute("aria-pressed", other === chosen); };
  for (const mate of MATES) {
    const button = document.createElement("button"), art = document.createElement("canvas"), grid = new Grid(art);
    grid.fit(10, 9, 1); art.removeAttribute("style"); grid.art(mate.art, 0, 0, mate.colors); grid.show();
    button.type = "button"; button.title = mate.name; button.append(art); button.setAttribute("aria-label", mate.name); button.setAttribute("aria-pressed", mate === state.mate);
    button.addEventListener("click", () => { state.mate = mate; pickOne(by("mates"), button); scenes.redraw(); scenes.hop(); });
    by("mates").append(button);
  }
  const show = () => { if (state.season !== "Off") by("window").src = "img/" + state.season.toLowerCase() + ".webp"; };
  for (const [season, words] of [["Winter", "Winter"], ["Spring", "Spring"], ["Summer", "Summer"], ["Autumn", "Autumn"], ["Off", "Off"]]) {
    const button = document.createElement("button"); button.type = "button"; button.textContent = words; button.setAttribute("aria-pressed", season === state.season);
    button.addEventListener("click", () => { state.season = season; scenes.sweep(); pickOne(by("seasons"), button); show(); scenes.redraw(); });
    by("seasons").append(button);
  }
  show();
})();
