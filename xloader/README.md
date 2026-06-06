# hace-io-xloader

XLoader - Static runtime capability selector for Cosda Devnet

## Description

XLoader selects which modules are active at startup based on a profile. All dispatch goes through the typed XLoader::dispatch() wrapper.

## Features

- `std` (default): Enable standard library support
- `governance`: Adds GovaMock capability
- `full`: All capabilities (implies governance)

## Usage

```toml
[dependencies]
hace-io-xloader = "0.1"
```

## Profiles

- `minimal`: AepeBasic + PlmeFile
- `governance`: All capabilities including GovaMock

## License

UNLICENSED - Internal Cosda Devnet use only