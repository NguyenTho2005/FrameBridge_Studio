import { expect, it } from "vitest";
import { placeFloatingMenu } from "./floatingPlacement";

it("flips a transport menu above its trigger near the bottom of the window", () => {
  expect(placeFloatingMenu({ left: 600, right: 690, top: 670, bottom: 700 }, 110, 140, 1280, 720, false, false))
    .toEqual({ left: 600, top: 524, direction: "up" });
});

it("keeps a wide, right-edge menu within the window gutters", () => {
  expect(placeFloatingMenu({ left: 1230, right: 1275, top: 70, bottom: 100 }, 280, 150, 1280, 720, false, true))
    .toEqual({ left: 990, top: 106, direction: "down" });
});

it("respects upward placement for the composer when there is room", () => {
  expect(placeFloatingMenu({ left: 350, right: 670, top: 440, bottom: 470 }, 280, 180, 1280, 720, true, true))
    .toEqual({ left: 390, top: 254, direction: "up" });
});
