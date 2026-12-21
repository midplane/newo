// Scrolling through the story plays newo: each frame is the app after one more key, rendered by
// the app itself (assets/hero.py). Keep `beats` in step with its `steps`.
const story = document.querySelector(".story");
if (story && window.Motion) {
  const { animate, scroll } = Motion;
  const img = story.querySelector(".window img");
  const chapters = [...story.querySelectorAll(".chapters li")];
  const title = story.querySelector(".chapter b");
  const words = story.querySelector(".chapter span");
  const caps = story.querySelector(".caps");
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const dark = matchMedia("(prefers-color-scheme: dark)");

  const chapterText = [
    ["Every account in one list.", "Savings, deposits, PPF, EPF, funds, stocks, gold, property and loans, grouped by who holds them."],
    ["Net worth over time.", "Every balance you record is kept, so you can see how your net worth has changed."],
    ["Where your money is.", "Group your net worth by asset class, liquidity, family member or account type."],
    ["Find anything.", "Press ⌘K on any screen to go to an account or do anything newo does."],
    ["Insurance cover.", "Health, term life and motor policies, with each person's cover and the next renewal."],
  ];
  const keys = [["j", "j"], ["t"], ["2", "j"], ["⌘K", "f", "u", "n", "d", "↵"], ["6"]];
  // [frame, chapter, keys pressed in the chapter, share of the scroll]
  const beats = [
    [0, 0, 0, 1.2], [1, 0, 1, 0.6], [2, 0, 2, 0.8],
    [3, 1, 1, 1.4],
    [5, 2, 1, 0.8], [6, 2, 2, 1],
    [7, 3, 1, 0.8], [8, 3, 2, 0.3], [9, 3, 3, 0.3], [10, 3, 4, 0.3], [11, 3, 5, 0.6], [12, 3, 6, 0.9],
    [13, 4, 1, 1.4],
  ];
  const total = beats.reduce((t, b) => t + b[3], 0);

  const src = (f) => `img/hero/${dark.matches ? "dark" : "light"}-${String(f).padStart(2, "0")}.webp`;
  let frames = {};
  const load = () => { frames = {}; for (const [f] of beats) { frames[f] = new Image(); frames[f].src = src(f); } };

  let beat = -1, chapter = -1;
  const show = (i) => {
    if (i === beat) return;
    const [f, c, pressed] = beats[i];
    const before = beat < 0 ? null : beats[beat];
    beat = i;
    const frame = frames[f];
    const put = () => { if (beats[beat][0] === f) img.src = frame.src; };
    frame.complete ? put() : frame.addEventListener("load", put, { once: true });

    if (c !== chapter) {
      chapter = c;
      chapters.forEach((li, n) => li.classList.toggle("on", n === c));
      title.textContent = chapterText[c][0];
      words.textContent = chapterText[c][1];
      caps.replaceChildren(...keys[c].map((k) => Object.assign(document.createElement("kbd"), { textContent: k })));
      if (!still) animate(".chapter", { opacity: [0, 1], y: [8, 0] }, { duration: 0.35, ease: "easeOut" });
    }
    [...caps.children].forEach((k, n) => {
      const down = n < pressed;
      const fresh = down && !k.classList.contains("down");
      k.classList.toggle("down", down);
      if (fresh && !still && before) animate(k, { y: [3, 0] }, { type: "spring", stiffness: 700, damping: 18 });
    });
  };

  story.classList.add("playing");
  img.src = src(0);
  story.querySelectorAll("source").forEach((s) => s.remove());
  load();
  show(0);
  dark.addEventListener("change", () => { load(); const b = beat; beat = -1; show(b); });

  scroll((p) => {
    let at = p * total, i = 0;
    while (i < beats.length - 1 && at >= beats[i][3]) { at -= beats[i][3]; i++; }
    show(i);
  }, { target: story, offset: ["start start", "end end"] });

  if (!still) {
    scroll(animate(img, { rotateX: [14, 0], scale: [0.94, 1], opacity: [0.6, 1] }, { ease: "linear" }),
      { target: story, offset: ["start end", "start 0.15"] });
  }
}
