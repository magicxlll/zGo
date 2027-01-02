#!/usr/bin/env python3
"""Receives typing traces from a zGo build made with `--features trace`.

Usage: trace_receiver.py LISTEN_IP PORT ALLOWED_PEER_IP OUTPUT_DIR
"""
import os
import socket
import sys
import time


def main() -> None:
    listen_ip, port, peer_ip, out_dir = sys.argv[1:5]
    os.umask(0o077)
    os.makedirs(out_dir, exist_ok=True)
    server = socket.create_server((listen_ip, int(port)))
    print(f"listening on {listen_ip}:{port}", flush=True)
    while True:
        conn, (addr, _) = server.accept()
        with conn:
            if addr != peer_ip:
                print(f"refused {addr}", flush=True)
                continue
            conn.setsockopt(socket.SOL_SOCKET, socket.SO_KEEPALIVE, 1)
            path = os.path.join(out_dir, time.strftime("trace-%Y%m%d-%H%M%S.jsonl"))
            print(f"receiving into {path}", flush=True)
            try:
                with open(path, "ab", buffering=0) as out:
                    while data := conn.recv(65536):
                        out.write(data)
            except OSError as err:
                print(f"connection lost: {err}", flush=True)
            print("disconnected", flush=True)


if __name__ == "__main__":
    main()
