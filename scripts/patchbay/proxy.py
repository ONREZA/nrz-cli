"""Isolated test relay. Only the lab's own TLS listener is reachable."""
import asyncio
import sys


async def copy(source, target):
    while data := await source.read(65536):
        target.write(data)
        await target.drain()


async def proxy(reader, writer):
    try:
        request = await asyncio.wait_for(reader.readuntil(b"\r\n\r\n"), 3)
        if not request.startswith(b"CONNECT 127.0.0.1:18443 "):
            return
        await asyncio.sleep(float(sys.argv[3]))
        remote, back = await asyncio.open_connection(sys.argv[2], 18443)
        writer.write(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        await writer.drain()
        streams = [asyncio.create_task(copy(reader, back)),
                   asyncio.create_task(copy(remote, writer))]
        _, pending = await asyncio.wait(streams, return_when=asyncio.FIRST_COMPLETED)
        for task in pending:
            task.cancel()
        await asyncio.gather(*streams, return_exceptions=True)
        back.close()
    except (OSError, asyncio.IncompleteReadError):
        pass
    finally:
        writer.close()


async def main():
    async with await asyncio.start_server(proxy, sys.argv[1], 31428) as server:
        await server.serve_forever()


asyncio.run(main())
