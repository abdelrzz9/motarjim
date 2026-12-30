import 'package:flutter/material.dart';

class GeneratedPage extends StatelessWidget {
  const GeneratedPage({super.key});

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      body: 
        Container(
          child: Column(
            children: [
              Form(
                child: Column(
                  children: [
                    const TextField(
                      decoration: InputDecoration(
                        border: OutlineInputBorder(),
                      ),
                    ),
                    ElevatedButton(
                      onPressed: () {},
                      child: 
                        Text('Submit'),
                    ),
                  ],
                ),
              ),
              const Spacer(),
            ],
          ),
        ),
    );
  }
}
