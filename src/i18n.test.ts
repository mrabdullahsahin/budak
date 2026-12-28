import { expect, test } from "vitest";
import { ago } from "./i18n";

const now = Date.UTC(2026, 11, 28, 12);
const before = (days: number) => now / 1000 - days * 86_400;

test("recent times are relative", () => {
  expect(ago(before(1), "en", now)).toBe("yesterday");
  expect(ago(before(3), "tr", now)).toBe("3 gün önce");
});

test("older times are dates, with the year only when it differs", () => {
  expect(ago(before(30), "en", now)).toBe("Nov 28");
  expect(ago(before(400), "tr", now)).toBe("23 Kas 2025");
});
