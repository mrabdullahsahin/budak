// Plays the name and grows the branch while it sounds. The page works without this script.
for (const button of document.querySelectorAll("[data-say]")) {
  button.hidden = false;
  let audio;
  button.addEventListener("click", async () => {
    audio ??= new Audio(button.dataset.say);
    const figure = button.closest(".name")?.querySelector(".tree");
    if (figure) {
      figure.classList.remove("grow");
      void figure.getBoundingClientRect(); // restarts the animation
      figure.classList.add("grow");
    }
    audio.currentTime = 0;
    try {
      await audio.play();
    } catch {
      location.href = button.dataset.say; // the file itself is still playable
    }
  });
}
