use std::io;
use std::io::Write;
use std::os::unix::net::UnixStream;
pub mod constants;
use constants::SOCKET_PATH;

fn main() {
    let commands = &[
        "Commands:",
        " (q): Quit Programm",
        " (l f): Enlarge Window by factor f",
        " (s f): Shrink Window by factor f",
        " (c a) and (C a):  (Rotate world by angle a)",
        " (up down left right f) Move world content up, down, left, rigth by value f",
        " (aspect | a): Rebuild apspect ratio",
        " (r): Reset world coordinates",
        " (read filename): Load Mandelbrot Data from a File in actually directory",
        " (d dir-name): Save world coordinates and generate small picture",
        " (D dir-name): Save MandelbrotPoints to disk",
    ];

    let mut stream = match UnixStream::connect(SOCKET_PATH) {
        Ok(stream) => stream,
        Err(e) => {
            panic!("Failed to connect to server: {}", e);
        }
    };
    //----------------- Backchannel
    // use std::io::BufReader;
    // let mut reader = BufReader::new(stream.try_clone().expect("Failed to clone stream"));
    //----------------- Backchannel

    for c in commands {
        println!("{}", c);
    }

    loop {
        let mut input_line = String::new();
        // Read a line from standard input
        let to_send = match io::stdin().read_line(&mut input_line) {
            Ok(_) => input_line.trim(),
            Err(e) => {
                panic!("Failed to connect to server: {}", e);
            }
        };
        stream
            .write_all(to_send.to_lowercase().as_bytes())
            .expect("Failed to send message");
        let _ = stream.flush();

        //----------------- Backchannel
        // Wait for the server's response
        // use std::io::BufRead;
        // let mut response_line = String::new();
        // reader
        //     .read_line(&mut response_line)
        //     .expect("Failed to read response from server");

        // println!("Server response: {}", response_line.trim());
        //----------------- Backchannel
    }
}

//
/*
                let words: Vec<&str> = input.trim().split_whitespace().collect();
                if words.len() <= 0 {
                    println!("Input empty");
                }
                match words[0] {
                    "l" => {
                        let enlarge=if words.len()<2{
                            1.2
                        }else{
                            words[1].parse::<f32>().unwrap()
                        };
                        println!("enlarge by {}", enlarge);
                    }
                    "q" => break 'cmd_loop,
                    _ => {
                        println!("other command")
                    }
                }

*/
