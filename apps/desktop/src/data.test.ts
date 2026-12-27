import { onlineManager, QueryObserver } from "@tanstack/react-query";
import { afterEach, expect, it, vi } from "vitest";
import { client, refresh } from "./data";

afterEach(() => onlineManager.setOnline(true));

it("인터넷이 끊겨도 앱 안의 데이터를 읽는다", async () => {
  onlineManager.setOnline(false);
  const read = client.fetchQuery({ queryKey: ["시험"], queryFn: () => "답" });
  const late = new Promise((r) => setTimeout(r, 200, "멈춤"));
  expect(await Promise.race([read, late])).toBe("답");
});

it("처음 읽는 중에 작업이 끝나면 다시 읽어, 하는 중으로 남지 않는다", async () => {
  let state = "running";
  const answers: (() => void)[] = [];
  const item = new QueryObserver(client, {
    queryKey: ["items", "시험"],
    queryFn: () => {
      const seen = state;
      return new Promise<string>((done) => answers.push(() => done(seen)));
    },
  });
  const stop = item.subscribe(() => {});
  state = "succeeded";
  const again = refresh();
  await vi.waitFor(() => expect(answers).toHaveLength(2));
  for (const answer of answers) answer();
  await again;
  expect(item.getCurrentResult().data).toBe("succeeded");
  stop();
});
