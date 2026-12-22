use proc_macro2::TokenStream;
use quote::quote;
use std::collections::BTreeSet;
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::{
    Error, FnArg, ForeignItem, ForeignItemFn, Ident, Item, ItemForeignMod, ItemMod, MetaList, Pat,
    Result, ReturnType, Token, Type,
};

#[proc_macro_attribute]
pub fn guarded(
    arguments: proc_macro::TokenStream,
    module: proc_macro::TokenStream,
) -> proc_macro::TokenStream {
    expand(arguments.into(), module.into())
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

#[derive(Default)]
struct TextFunctions {
    errors: BTreeSet<Ident>,
    texts: BTreeSet<Ident>,
}

impl TextFunctions {
    fn parse(arguments: TokenStream) -> Result<Self> {
        let mut functions = Self::default();
        let lists = Punctuated::<MetaList, Token![,]>::parse_terminated.parse2(arguments)?;
        for list in lists {
            let names = list.parse_args_with(Punctuated::<Ident, Token![,]>::parse_terminated)?;
            if list.path.is_ident("error_text") {
                functions.errors.extend(names);
            } else if list.path.is_ident("text") {
                functions.texts.extend(names);
            } else {
                return Err(Error::new(list.path.span(), "use error_text or text"));
            }
        }
        Ok(functions)
    }
}

fn is_string(output: &ReturnType) -> bool {
    matches!(output, ReturnType::Type(_, ty) if matches!(&**ty, Type::Path(path) if path.path.is_ident("String")))
}

fn is_rust_block(block: &ItemForeignMod) -> bool {
    block
        .abi
        .name
        .as_ref()
        .is_some_and(|name| name.value() == "Rust")
}

fn argument_names(function: &ForeignItemFn) -> Result<Vec<&Ident>> {
    function
        .sig
        .inputs
        .iter()
        .map(|input| match input {
            FnArg::Typed(argument) => match &*argument.pat {
                Pat::Ident(name) => Ok(&name.ident),
                other => Err(Error::new(other.span(), "name this argument")),
            },
            FnArg::Receiver(receiver) => Err(Error::new(
                receiver.span(),
                "the guard cannot wrap a method; declare a free function",
            )),
        })
        .collect()
}

fn wrapper(function: &ForeignItemFn, functions: &TextFunctions) -> Result<TokenStream> {
    let name = &function.sig.ident;
    let inputs = &function.sig.inputs;
    let output = &function.sig.output;
    let arguments = argument_names(function)?;
    let guard = match (
        is_string(output),
        functions.errors.contains(name),
        functions.texts.contains(name),
    ) {
        (true, true, false) => quote!(guard_error_text),
        (true, false, true) | (false, false, false) => quote!(guard),
        (true, _, _) => {
            return Err(Error::new(
                name.span(),
                "put this function in error_text if an empty string means success, or in text",
            ));
        }
        (false, _, _) => return Err(Error::new(name.span(), "only a String can be in a list")),
    };
    Ok(quote! {
        #[allow(clippy::too_many_arguments, reason = "the bridge declares the arguments")]
        pub fn #name(#inputs) #output {
            crate::fault::#guard(stringify!(#name), || crate::#name(#(#arguments),*))
        }
    })
}

fn expand(arguments: TokenStream, module: TokenStream) -> Result<TokenStream> {
    let functions = TextFunctions::parse(arguments)?;
    let module: ItemMod = syn::parse2(module)?;
    let name = &module.ident;
    let mut wrappers = Vec::new();
    let mut opaque = Vec::new();
    let content = module.content.iter().flat_map(|(_, items)| items);
    for block in content.filter_map(|item| match item {
        Item::ForeignMod(block) if is_rust_block(block) => Some(block),
        _ => None,
    }) {
        for item in &block.items {
            match item {
                ForeignItem::Fn(function) => wrappers.push(wrapper(function, &functions)?),
                ForeignItem::Type(ty) => opaque.push(&ty.ident),
                other => return Err(Error::new(other.span(), "the guard cannot wrap this item")),
            }
        }
    }
    Ok(quote! {
        mod guarded {
            pub use crate::{#(#opaque),*};
            use #name::*;
            #(#wrappers)*
            #module
        }
        pub use guarded::#name;
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expanded(
        arguments: TokenStream,
        functions: TokenStream,
    ) -> std::result::Result<String, String> {
        expand(
            arguments,
            quote! { pub mod ffi { extern "Rust" { type Engine; #functions } } },
        )
        .map(|tokens| tokens.to_string())
        .map_err(|error| error.to_string())
    }

    #[test]
    fn each_function_gets_a_guard() {
        let code = expanded(
            quote!(),
            quote!(
                fn rows(engine: &Engine, page: u32) -> u64;
            ),
        )
        .unwrap();
        assert!(
            code.contains("crate :: fault :: guard (stringify ! (rows)"),
            "{code}"
        );
        assert!(code.contains("crate :: rows (engine , page)"), "{code}");
    }

    #[test]
    fn a_string_function_must_say_what_an_empty_string_means() {
        let save = quote!(
            fn save(path: &str) -> String;
        );
        assert!(
            expanded(quote!(), save.clone())
                .unwrap_err()
                .contains("empty string means success")
        );
        assert!(
            expanded(quote!(error_text(save)), save)
                .unwrap()
                .contains("guard_error_text")
        );
    }

    #[test]
    fn a_method_is_refused() {
        assert!(
            expanded(
                quote!(),
                quote!(
                    fn rows(self: &Engine) -> u64;
                )
            )
            .unwrap_err()
            .contains("free function")
        );
    }
}
