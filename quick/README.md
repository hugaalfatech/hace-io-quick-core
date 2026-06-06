# hace-io-quick

Quick Core - Execution-native QUIC transport kernel

## Description

Quick provides QUIC-based transport primitives for Cosda Devnet, focusing on fn-teleport execution transport.

## Features

- `bbr`: Enable BBR congestion control
- `ultra-stream`: Enable ultra-stream support
- `quic-stack`: Enable QUIC server stack (requires async-trait, rcgen, rustls)

## Usage

```toml
[dependencies]
hace-io-quick = "0.1"
```

## License

UNLICENSED - Internal Cosda Devnet use only