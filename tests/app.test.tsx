// @vitest-environment jsdom
import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { App } from "../src/App";

it("gerçek parola girilmemesi için uyarır ve giriş alanı sunmaz", () => {
  const { container } = render(<App />);
  expect(screen.getByRole("status").textContent).toContain(
    "gerçek parola girmeyin",
  );
  expect(container.querySelector("input, textarea")).toBeNull();
});
