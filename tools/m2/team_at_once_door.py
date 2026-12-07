"""One line at a door's socket (hosts/node/src/door.rs): a JSON-RPC 2.0 request of <method> with <params>, and the one
answer line it gives, printed as it came. tools/m2/team_at_once.sh reads the frames waiting for a call (`acts_to_sign`)
and tells a call once (`call`) with it, each proved by a proof `oneiron --as <folder> prove <call>` printed.
    python3 -I tools/m2/team_at_once_door.py <socket> <method> <params as JSON>
Exit 0 with the answer printed, 1 when the socket gave no answer line."""
import json
import socket
import sys


def main():
    if len(sys.argv) != 4:
        print(__doc__, file=sys.stderr)
        return 2
    path, method, params = sys.argv[1], sys.argv[2], json.loads(sys.argv[3])
    line = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}) + "\n"
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
        s.settimeout(120)
        s.connect(path)
        s.sendall(line.encode())
        got = b""
        while not got.endswith(b"\n"):
            part = s.recv(65536)
            if not part:
                break
            got += part
    if not got.strip():
        print("the door gave no answer line", file=sys.stderr)
        return 1
    print(got.decode().strip())
    return 0


if __name__ == "__main__":
    sys.exit(main())
