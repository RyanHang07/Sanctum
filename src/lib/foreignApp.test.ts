import { foreignAppNote } from "./foreignApp";
import { setPlatform } from "./platform";

afterEach(() => setPlatform("windows"));

describe("foreignAppNote", () => {
  it("on Windows, flags a custom Mac app only", () => {
    expect(foreignAppNote("com.example.custom")).toBe("On your Mac devices");
    expect(foreignAppNote("com.hnc.discord")).toBeNull();
    expect(foreignAppNote("custom.exe")).toBeNull();
  });

  it("on a Mac, flags a custom Windows app only", () => {
    setPlatform("mac");
    expect(foreignAppNote("custom.exe")).toBe("On your Windows devices");
    expect(foreignAppNote("discord.exe")).toBeNull();
    expect(foreignAppNote("com.example.custom")).toBeNull();
  });
});
