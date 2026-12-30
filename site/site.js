// The pages work without this script. It adds the demo, the sound and the copy buttons.

// The name's branch grows when it is first seen, and again with each playback.
const tree = document.querySelector(".tree");
const grow = () => {
  tree.classList.remove("grow");
  void tree.getBoundingClientRect(); // restarts the animation
  tree.classList.add("grow");
};
if (tree) {
  new IntersectionObserver((entries, observer) => {
    if (!entries.some((e) => e.isIntersecting)) return;
    observer.disconnect();
    grow();
  }, { threshold: 0.6 }).observe(tree);
}

let playing;
for (const button of document.querySelectorAll("[data-say]")) {
  button.hidden = false;
  button.addEventListener("click", async () => {
    playing?.pause();
    const audio = (playing = new Audio(button.dataset.say));
    const stop = () => button.classList.remove("playing");
    audio.addEventListener("ended", stop);
    audio.addEventListener("pause", stop);
    if (tree) grow();
    try {
      await audio.play();
      button.classList.add("playing");
    } catch {
      location.href = button.dataset.say; // the file itself can still be played
    }
  });
}

const status = document.createElement("div");
status.className = "sr-only";
status.setAttribute("role", "status");
document.body.append(status);
for (const button of document.querySelectorAll("[data-copy]")) {
  const target = button.querySelector("span") ?? button;
  const label = target.textContent;
  let timer;
  button.addEventListener("click", async () => {
    await navigator.clipboard.writeText(button.dataset.copy);
    target.textContent = status.textContent = button.dataset.copied;
    clearTimeout(timer);
    timer = setTimeout(() => {
      target.textContent = label;
      status.textContent = "";
    }, 1600);
  });
}

// The app needs the width of a computer screen, so the demo is offered only there.
const frame = document.querySelector("main.home [data-demo]");
if (frame) {
  const button = frame.querySelector(".try");
  const wide = matchMedia("(min-width: 1000px)");
  const update = () => (button.hidden = !wide.matches);
  wide.addEventListener("change", update);
  update();
  button.addEventListener("click", () => {
    const demo = document.createElement("iframe");
    demo.src = frame.dataset.demo;
    demo.title = frame.dataset.title;
    // Keep the picture until the app has drawn itself.
    demo.addEventListener("load", () => setTimeout(() => {
      frame.classList.add("live");
      button.remove();
      demo.focus();
    }, 150));
    frame.append(demo);
    button.disabled = true;
    wide.removeEventListener("change", update);
  });
}

// Download buttons name the visitor's system. The file itself starts on the download page,
// next to the steps for opening it the first time.
const agent = navigator.userAgent;
const phone = /Android|iPhone|iPad/.test(agent) || (agent.includes("Mac OS") && navigator.maxTouchPoints > 1);
const system = phone ? null : agent.includes("Windows") ? "windows" : agent.includes("Mac OS") ? "macos" : null;
for (const button of document.querySelectorAll("[data-windows]")) {
  if (!system) break;
  button.textContent = button.dataset[system];
  button.hash = system;
  button.addEventListener("click", () => sessionStorage.setItem("download", system));
}
for (const link of document.querySelectorAll("main.download .button")) {
  link.addEventListener("click", () => {
    const status = link.closest("section").querySelector(".started");
    status.textContent = status.dataset.text;
  });
}
const wanted = sessionStorage.getItem("download");
if (wanted && document.querySelector("main.download")) {
  sessionStorage.removeItem("download"); // so that reloading does not download again
  document.querySelector(`#${CSS.escape(wanted)} .button`)?.click();
}
