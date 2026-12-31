import { expect, it } from "vitest";
import { wholeCharacters } from "./typedText";

it("an emoji in two halves arrives whole, and a lone half does not arrive", () => {
  const whole = wholeCharacters();
  expect(whole("ls è 日本 🚀\r")).toBe("ls è 日本 🚀\r");
  expect(whole("a\ud83d")).toBe("a");
  expect(whole("\ude80b")).toBe("🚀b");
  expect(whole("\ud83d")).toBe("");
  expect(whole("🚀")).toBe("🚀");
  expect(whole("\ude80x")).toBe("x");
});
