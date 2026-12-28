// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 Joe Pearson
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use std::fs::read;
use std::io::{IsTerminal, stdout};

use clap::{ArgGroup, Parser};
use efb::handbook;
use efb::prelude::*;

const EXAMPLES: &str = "\
Examples:
  Hamburg to Itzehoe with wind from 290° at 20 kt, 107 kt cruise speed
  and 2500 ft cruise altitude:

    route --a424-23 arinc_ed.pc \"29020KT N0107 A025 EDDH N2 N1 DCT EDHF\"

";

/// Decodes a route prompt and prints the legs of the route
///
/// The route is decoded against the navigation data of all files, which
/// can be of different formats. At least one file is required.
#[derive(Parser, Debug)]
#[command(
    verbatim_doc_comment,
    after_help = EXAMPLES,
    group = ArgGroup::new("nd")
        .args(["a424_17", "a424_18", "a424_23", "aixm", "help_handbook"])
        .required(true)
        .multiple(true)
)]
struct Cli {
    /// ARINC 424-17 file to read, can be repeated
    #[arg(long, value_name = "FILE")]
    a424_17: Vec<String>,

    /// ARINC 424-18 file to read, can be repeated
    #[arg(long, value_name = "FILE")]
    a424_18: Vec<String>,

    /// ARINC 424-23 file to read, can be repeated (download from e.g. https://www.openflightmaps.org)
    #[arg(long, value_name = "FILE")]
    a424_23: Vec<String>,

    /// AIXM 5.x file to read, can be repeated
    #[arg(long, value_name = "FILE")]
    aixm: Vec<String>,

    /// Print the handbook
    #[arg(long, conflicts_with = "prompt")]
    help_handbook: bool,

    /// Route prompt, quoted as one argument
    ///
    /// Space separated wind, speed, level, airports and waypoints:
    ///
    ///   29020KT  wind from 290° at 20 kt
    ///   N0107    cruise speed of 107 kt
    ///   A025     cruise altitude of 2500 ft
    ///   EDDH     airport, EDDH33 selects the runway
    ///   N2       waypoint
    ///   DCT      separates two terminal areas
    ///
    /// The full syntax is printed by --help-handbook.
    #[arg(verbatim_doc_comment, required_unless_present = "help_handbook")]
    prompt: Option<String>,
}

fn main() -> Result<(), String> {
    env_logger::init();

    let args = Cli::parse();

    // clap requires the prompt unless the handbook is asked for
    let Some(prompt) = args.prompt else {
        let text = format!("{}\n{}", handbook::ROUTE, handbook::ROUTE_PROMPT);
        // a pipe or file gets the plain Markdown
        if stdout().is_terminal() {
            termimad::print_text(&text);
        } else {
            print!("{text}");
        }
        return Ok(());
    };

    let mut partitions = Vec::new();

    for (files, version) in [
        (&args.a424_17, A424Version::V17),
        (&args.a424_18, A424Version::V18),
        (&args.a424_23, A424Version::V23),
    ] {
        for file in files {
            let data = read(file).map_err(|e| e.to_string())?;
            partitions.push(
                NavigationData::try_from_arinc424(&data, version).map_err(|e| e.to_string())?,
            );
        }
    }

    if !args.aixm.is_empty() {
        let files = args
            .aixm
            .iter()
            .map(read)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        let messages: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
        partitions.push(NavigationData::try_from_aixm(&messages).map_err(|e| e.to_string())?);
    }

    let mut fms = FMS::new();

    fms.modify_nd(|nd| nd.concat(partitions))
        .and_then(|_| fms.decode(prompt))
        .inspect(|_| {
            println!("{}", fms.print(40)); // the line length is set to 40 character
        })
        .map_err(|e| e.to_string())
}
