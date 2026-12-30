import { expect, test } from "vitest";
import { fileName, matching, repoValue } from "./match";

const repo = (path: string) => ({ name: path.split(/[\\/]/).at(-1)!, path });
const repos = ["/code/shop", "/code/work/api", "/code/home/api", "C:\\code\\old\\api", "/a/x/site", "/b/x/site"].map(repo);

test("a repository is found by its name, or with its folder if there are several", () => {
  expect(matching("shop", repos)).toEqual([repos[0]]);
  expect(matching("api", repos)).toHaveLength(3);
  expect(matching("work/api", repos)).toEqual([repos[1]]);
  expect(matching("old/api", repos)).toEqual([repos[3]]);
  expect(matching("Shop", repos)).toEqual([]);
  expect(matching("ork/api", repos)).toEqual([]);
  expect(matching("", repos)).toEqual([]);
});

test("the written name leads back to the same repository", () => {
  expect(repos.map((r) => repoValue(r, repos))).toEqual(["shop", "work/api", "home/api", "old/api", "a/x/site", "b/x/site"]);
  for (const r of repos) expect(matching(repoValue(r, repos), repos)).toEqual([r]);
});

test("names of files leave out what some systems do not allow", () => {
  expect(fileName(".dotfiles")).toBe("dotfiles");
  expect(fileName("work/api")).toBe("work api");
  expect(fileName(' Shop: "sell" it?.')).toBe("Shop sell it");
});
