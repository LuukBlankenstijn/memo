use schemars::generate::SchemaSettings;
use schemars::{JsonSchema, Schema};

use crate::api::{Reply, Request};
use crate::watch::Changes;

fn output_schema<T: JsonSchema>() -> Schema {
    SchemaSettings::draft2020_12()
        .for_serialize()
        .into_generator()
        .into_root_schema_for::<T>()
}

pub fn request() -> Schema {
    schemars::schema_for!(Request)
}

pub fn reply() -> Schema {
    output_schema::<Reply>()
}

pub fn changes() -> Schema {
    output_schema::<Changes>()
}
