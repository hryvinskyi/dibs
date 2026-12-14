//! The model loaded and run: the tokenizer and the BERT weights, on a thread pool of its own.

use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use candle_core::{D, Device, IndexOp, Tensor};
use candle_nn::VarBuilder;
use candle_transformers::models::bert::{BertModel, Config, DTYPE};
use rayon::{ThreadPool, ThreadPoolBuilder};
use tokenizers::{PaddingParams, Tokenizer, TruncationParams};

use yw_app::ports::{EmbedError, Embedder, ModelId, TextRole, Vector};

use crate::digests::{EXPECTED, expected_files};
use crate::error::{LoadError, RunError};
use crate::files::{CONFIG_FILE, TOKENIZER_FILE, WEIGHTS_FILE, model_version, read_files};

/// The model's name, as the vectors it makes record it.
pub const MODEL_NAME: &str = "bge-small-en-v1.5";

/// What the model's authors prescribe to put before a phrase searched with, so that it lies close
/// to the passages that answer it rather than to phrases like it.
const QUERY_PREFIX: &str = "Represent this sentence for searching relevant passages: ";

/// The most tokens of a text the model reads: the positions it was trained with.
const MOST_TOKENS: usize = 512;

/// How many texts are embedded in one pass of the model.
const BATCH: usize = 32;

/// `bge-small-en-v1.5`, loaded from its files and run on the CPU.
pub struct CandleEmbedder {
    model: ModelId,
    loaded: Arc<Loaded>,
}

/// What a pass of the model needs; shared with the blocking threads the passes run on.
struct Loaded {
    bert: BertModel,
    tokenizer: Tokenizer,
    threads: ThreadPool,
}

impl CandleEmbedder {
    /// The model built from the files in `dir`, running its work on `threads` threads. It reads
    /// and checks some 130 MB, so it is called once, at start-up, off the async runtime.
    ///
    /// # Errors
    /// [`LoadError::Digests`] when the list of expected digests built in is not valid;
    /// [`LoadError::Files`] naming every file that is missing, unreadable or not the expected one;
    /// [`LoadError::Invalid`] when an expected file cannot be loaded; [`LoadError::Threads`] when
    /// the thread pool cannot be started.
    pub fn load(dir: &Path, threads: NonZeroUsize) -> Result<Self, LoadError> {
        let files = expected_files(EXPECTED).map_err(LoadError::Digests)?;
        let bytes = read_files(dir, files)?;
        let model = ModelId::new(MODEL_NAME, &model_version(&files)).map_err(LoadError::Model)?;
        let config: Config =
            serde_json::from_slice(&bytes.config).map_err(|error| LoadError::Invalid {
                file: CONFIG_FILE,
                source: Box::new(error),
            })?;
        let invalid_tokenizer = |source| LoadError::Invalid {
            file: TOKENIZER_FILE,
            source,
        };
        let mut tokenizer = Tokenizer::from_bytes(&bytes.tokenizer).map_err(invalid_tokenizer)?;
        tokenizer.with_padding(Some(PaddingParams::default()));
        tokenizer
            .with_truncation(Some(TruncationParams {
                max_length: MOST_TOKENS,
                ..TruncationParams::default()
            }))
            .map_err(invalid_tokenizer)?;
        let invalid_weights = |error: candle_core::Error| LoadError::Invalid {
            file: WEIGHTS_FILE,
            source: Box::new(error),
        };
        let weights = VarBuilder::from_buffered_safetensors(bytes.weights, DTYPE, &Device::Cpu)
            .map_err(invalid_weights)?;
        let bert = BertModel::load(weights, &config).map_err(invalid_weights)?;
        let threads = ThreadPoolBuilder::new()
            .num_threads(threads.get())
            .thread_name(|index| format!("yw-embed-{index}"))
            .build()
            .map_err(LoadError::Threads)?;
        Ok(Self {
            model,
            loaded: Arc::new(Loaded {
                bert,
                tokenizer,
                threads,
            }),
        })
    }
}

/// What goes before a text of this role.
fn prefix(role: TextRole) -> &'static str {
    match role {
        TextRole::Query => QUERY_PREFIX,
        TextRole::Document => "",
    }
}

impl Loaded {
    /// The vectors of `texts`, on the model's own threads.
    fn embed(&self, texts: Vec<String>) -> Result<Vec<Vector>, RunError> {
        self.threads.install(|| self.pass(texts))
    }

    /// One pass of the model over `texts`: the output for each text's first token, scaled to
    /// length one.
    fn pass(&self, texts: Vec<String>) -> Result<Vec<Vector>, RunError> {
        let count = texts.len();
        let encodings = self
            .tokenizer
            .encode_batch(texts, true)
            .map_err(RunError::Tokenize)?;
        let length = encodings.first().map_or(0, |encoding| encoding.len());
        let mut ids = Vec::with_capacity(count * length);
        let mut mask = Vec::with_capacity(count * length);
        for encoding in &encodings {
            ids.extend_from_slice(encoding.get_ids());
            mask.extend_from_slice(encoding.get_attention_mask());
        }
        let ids = Tensor::from_vec(ids, (count, length), &Device::Cpu)?;
        let mask = Tensor::from_vec(mask, (count, length), &Device::Cpu)?;
        let types = ids.zeros_like()?;
        let output = self.bert.forward(&ids, &types, Some(&mask))?;
        let first = output.i((.., 0))?;
        let length_one = first.broadcast_div(&first.sqr()?.sum_keepdim(D::Minus1)?.sqrt()?)?;
        length_one
            .to_vec2::<f32>()?
            .into_iter()
            .map(|values| Vector::new(values).map_err(RunError::Vector))
            .collect()
    }
}

#[async_trait]
impl Embedder for CandleEmbedder {
    fn model(&self) -> ModelId {
        self.model.clone()
    }

    async fn embed(&self, texts: &[String], role: TextRole) -> Result<Vec<Vector>, EmbedError> {
        let mut vectors = Vec::with_capacity(texts.len());
        for batch in texts.chunks(BATCH) {
            let inputs: Vec<String> = batch
                .iter()
                .map(|text| format!("{}{text}", prefix(role)))
                .collect();
            let loaded = self.loaded.clone();
            let made = tokio::task::spawn_blocking(move || loaded.embed(inputs))
                .await
                .map_err(RunError::Thread)
                .and_then(|made| made)
                .map_err(|error| EmbedError::Failed(Box::new(error)))?;
            vectors.extend(made);
        }
        Ok(vectors)
    }
}
