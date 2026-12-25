import { describe, expect, it } from "vitest";
import { RemoteFolder } from "./remoteFolder";

describe("the folder of a remote shell", () => {
  it("comes from the title or from OSC 7", () => {
    const at = new RemoteFolder();
    expect(at.sftpPath).toBeNull();
    at.onTitle("me@web: ~");
    expect(at.sftpPath).toBe(".");
    at.onTitle("me@web:~/my site");
    expect(at.sftpPath).toBe("./my site");
    at.onTitle("vim notes.txt");
    expect(at.sftpPath).toBe("./my site");
    at.onReport("file://web.example.com/srv/a%20b");
    expect(at.sftpPath).toBe("/srv/a b");
    at.onReport("file://web/%E0%A4%A");
    expect(at.sftpPath).toBe("/srv/a b");
  });

  it("is unknown while the shell is on another host", () => {
    const at = new RemoteFolder();
    at.onTitle("me@web: /srv");
    at.onTitle("root@db: /var/lib");
    expect(at.sftpPath).toBeNull();
    at.onTitle("me@web: /srv");
    expect(at.sftpPath).toBe("/srv");
    at.reset();
    expect(at.sftpPath).toBeNull();
  });
});
