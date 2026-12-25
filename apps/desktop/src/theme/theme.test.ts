import { expect, test } from "vitest";
import css from "../styles.css?raw";

function tokens(selector: string) {
  const block = css.split(`\n${selector} {`)[1]?.split("}")[0] ?? "";
  return new Map(
    [...block.matchAll(/--([a-z]+): (#[0-9a-f]{6});/g)].map(([, name, color]) => [name, color]),
  );
}

/** The contrast of WCAG 2: from 1 to 21. */
function contrast(one: string, other: string) {
  const [light, dark] = [one, other]
    .map((color) => {
      const [r = 0, g = 0, b = 0] = [1, 3, 5].map((at) => {
        const part = Number.parseInt(color.slice(at, at + 2), 16) / 255;
        return part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * r + 0.7152 * g + 0.0722 * b;
    })
    .sort((a, b) => b - a) as [number, number];
  return (light + 0.05) / (dark + 0.05);
}

test.each([":root", ':root[data-theme="dark"]'])("%s can be read and seen", (selector) => {
  const color = tokens(selector);
  const names = ["background", "surface", "foreground", "muted", "border", "control", "focus"];
  expect([...color.keys()]).toEqual(names);
  const least = { foreground: 4.5, muted: 4.5, control: 3, focus: 3 };
  for (const [name, minimum] of Object.entries(least)) {
    for (const behind of ["background", "surface"]) {
      const found = contrast(color.get(name) ?? "", color.get(behind) ?? "");
      expect(found, `${name} on ${behind}`).toBeGreaterThanOrEqual(minimum);
    }
  }
});

test("the contrast is the one of WCAG", () => {
  expect(contrast("#000000", "#ffffff")).toBeCloseTo(21);
  expect(contrast("#767676", "#ffffff")).toBeCloseTo(4.54, 2);
  expect(contrast("#ffffff", "#ffffff")).toBe(1);
});
