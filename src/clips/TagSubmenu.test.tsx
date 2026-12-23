import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";

import { TagSubmenu } from "./TagSubmenu";

afterEach(cleanup);

const noop = () => {};

describe("TagSubmenu", () => {
  it("ホバーで開き、付いているタグだけ ON になる（大小文字は無視）", () => {
    render(<TagSubmenu tags={["SQL"]} allTags={["fav", "sql"]} onChange={noop} onNew={noop} />);
    expect(screen.queryByText("fav")).toBeNull();
    fireEvent.mouseEnter(screen.getByText("Add tag").closest(".submenu") as Element);
    expect(screen.getByRole("button", { name: "fav" }).getAttribute("aria-pressed")).toBe("false");
    expect(screen.getByRole("button", { name: "sql" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("クリックで付け外しし、メニューは開いたまま", () => {
    const onChange = vi.fn();
    render(<TagSubmenu tags={["sql"]} allTags={["fav", "sql"]} onChange={onChange} onNew={noop} />);
    fireEvent.click(screen.getByText("Add tag"));
    fireEvent.click(screen.getByText("fav"));
    expect(onChange).toHaveBeenLastCalledWith(["sql", "fav"]);
    fireEvent.click(screen.getByText("sql"));
    expect(onChange).toHaveBeenLastCalledWith([]);
    expect(screen.getByText("fav")).toBeTruthy();
  });

  it("最後の 1 件から外して一覧から消えたタグも、開いている間は残る", () => {
    const { rerender } = render(
      <TagSubmenu tags={["fav"]} allTags={["fav"]} onChange={noop} onNew={noop} />,
    );
    fireEvent.click(screen.getByText("Add tag"));
    rerender(<TagSubmenu tags={[]} allTags={[]} onChange={noop} onNew={noop} />);
    expect(screen.getByRole("button", { name: "fav" }).getAttribute("aria-pressed")).toBe("false");
  });

  it("タグが 1 つも無くても「新しいタグ」は選べる", () => {
    const onNew = vi.fn();
    render(<TagSubmenu tags={[]} allTags={[]} onChange={noop} onNew={onNew} />);
    fireEvent.click(screen.getByText("Add tag"));
    fireEvent.click(screen.getByText("New tag…"));
    expect(onNew).toHaveBeenCalledTimes(1);
  });
});
