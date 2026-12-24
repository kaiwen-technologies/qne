// Asks the host for files without end.
let count = 0;
function load() {
  const image = new Image();
  image.onload = image.onerror = load;
  image.src = `missing.png?${count++}`;
}
for (let i = 0; i < 50; i++) load();
