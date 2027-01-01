import { expect, test } from "vitest";
import {
  following,
  inOrder,
  percent,
  readMoney,
  report,
  shift,
  table,
} from "../finance/ui/finance.js";

const entry = (date, cents, category = "", more = {}) => ({
  id: `${date}${cents}`,
  created: cents,
  out: true,
  text: "",
  date,
  cents,
  category,
  ...more,
});

test("money is read as people write it, and counted exactly", () => {
  expect(readMoney("1.234,56", "tr")).toBe(123456);
  expect(readMoney("1,234.56", "en")).toBe(123456);
  expect(readMoney("0,1", "tr")).toBe(10);
  expect(readMoney("1.15", "en")).toBe(115);
  for (const text of ["", "0", "-5", "x", "0.001", "99999999999"])
    expect(readMoney(text, "en")).toBeUndefined();
  const some = Array.from({ length: 3 }, () => entry("2027-01-01", 10));
  expect(report(some).expenses).toBe(30);
});

test("what is regular comes again on its day, or on the last one of the month", () => {
  const dates = (per, date, times) => {
    const regular = { per, date, day: Number(date.slice(8)) };
    return Array.from({ length: times }, () => {
      regular.date = following(regular);
      return regular.date;
    });
  };
  expect(dates("month", "2027-01-31", 3)).toEqual(["2027-02-28", "2027-03-31", "2027-04-30"]);
  expect(dates("month", "2027-12-05", 1)).toEqual(["2028-01-05"]);
  expect(dates("year", "2028-02-29", 4)).toEqual([
    "2029-02-28",
    "2030-02-28",
    "2031-02-28",
    "2032-02-29",
  ]);
  expect(dates("year", "2027-12-31", 1)).toEqual(["2028-12-31"]);
  expect(dates("week", "2027-12-29", 1)).toEqual(["2028-01-05"]);
});

test("how much of a budget is spent", () => {
  for (const cents of [29, 57, 58, 99]) expect(percent(cents * 100, 10000)).toBe(cents);
  expect(percent(9999, 10000)).toBe(99);
  expect(percent(12000, 10000)).toBe(120);
});

test("another month or year", () => {
  expect(shift("2027-01", -1)).toBe("2026-12");
  expect(shift("2027-12", 1)).toBe("2028-01");
  expect(shift("2027", -1)).toBe("2026");
});

test("a report puts a category together however it is written, with its budget", () => {
  const entries = inOrder([
    entry("2027-01-02", 500, "MARKET"),
    entry("2027-01-03", 700, "market"),
    entry("2027-01-04", 900, "Kira"),
    entry("2027-01-05", 5000, "Maaş", { out: false }),
  ]);
  expect(
    report(entries, [
      { category: "Market", cents: 1000 },
      { category: "Spor", cents: 50 },
    ]),
  ).toEqual({
    income: 5000,
    expenses: 2100,
    left: 2900,
    earned: [{ category: "Maaş", cents: 5000 }],
    spent: [
      { category: "market", cents: 1200, budget: 1000 },
      { category: "Kira", cents: 900 },
      { category: "Spor", cents: 0, budget: 50 },
    ],
  });
});

test("a table for other programs", () => {
  const entries = [
    entry("2027-01-03", 123405, "Ev", { text: 'Masa "büyük"; iki' }),
    entry("2027-01-02", 5, "=1+1", { out: false, text: "@a" }),
  ];
  const heads = ["Tarih", "Kategori", "Açıklama", "Tutar"];
  expect(table(entries, heads, "tr")).toBe(
    `"Tarih";"Kategori";"Açıklama";"Tutar"\r\n2027-01-02;"'=1+1";"'@a";0,05\r\n` +
      `2027-01-03;"Ev";"Masa ""büyük""; iki";-1234,05\r\n`,
  );
  expect(table(entries, heads, "en")).toContain('"Ev","Masa ""büyük""; iki",-1234.05');
});
