// Scripts and styles have to be in files: Qne blocks them inside a page.
const texts = {
  en: (count) => `Clicked ${count} times`,
  tr: (count) => `${count} kez tıklandı`,
};
const button = document.querySelector("#add");
let count = 0;

function show({ language }) {
  button.textContent = texts[language](count);
}

show(await qne.ready);
qne.onContext(show);
button.addEventListener("click", () => {
  count += 1;
  show(qne.context);
});
