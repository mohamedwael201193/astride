#!/usr/bin/env bun
import { StdioServerTransport } from "@modelcontextprotocol/sdk/server/stdio.js";
import { connect } from "virtax";

import { server } from "./tools.ts";

// VIRTAX_API names the cluster's API and VIRTAX_API_KEY proves who calls, as vx reads them.
await server(await connect()).connect(new StdioServerTransport());
